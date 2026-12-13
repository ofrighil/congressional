use std::cmp::Reverse;
use std::error::Error as _;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use congressional::client::Client;
use congressional::model::{Bill, Member, NameQuery, ordinal};
use congressional::service::{Service, Snapshot, Source, Sourced};
use congressional_cache::db::{self, Db};
use congressional_cache::store::Store;
use congressional_core::http::ApiKey;
use congressional_core::ids::{BioguideId, Chamber, Congress};
use congressional_core::state::HouseSeat;
use congressional_report::member::MemberReport;
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::Serialize;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Cache database [default: $CONGRESSIONAL_DATA_DIR/congressional.db, else $XDG_DATA_HOME/congressional/congressional.db, else ~/.local/share/congressional/congressional.db]
    #[arg(long, global = true, value_name = "PATH")]
    db: Option<PathBuf>,
    /// Answer from the cache only; never use the network or read the API key
    #[arg(long, global = true)]
    offline: bool,
    /// Answer from the network only; never open or create the cache
    #[arg(long, global = true, conflicts_with_all = ["offline", "db"])]
    no_cache: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Fetch fresh data into the cache
    Refresh {
        #[command(subcommand)]
        what: Refresh,
    },
    /// List current members of one chamber
    Members {
        chamber: ChamberArg,
        #[arg(long)]
        json: bool,
    },
    /// Search members by name, current or former
    Search {
        /// Words from the name, in any order; case and accents are ignored
        #[arg(required = true)]
        name: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Show one member
    Member {
        id: BioguideId,
        #[arg(long)]
        json: bool,
    },
    /// Write a PDF report for one member
    Report {
        id: BioguideId,
        /// Output file [default: ./<ID>.pdf, or ./<ID>.json with --data-only]
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Write the report's JSON data instead of the PDF
        #[arg(long)]
        data_only: bool,
    },
}

#[derive(Subcommand)]
enum Refresh {
    /// The current member list
    Members,
    /// One member's details and sponsored bills
    Member { id: BioguideId },
}

#[derive(Debug, thiserror::Error)]
enum CliError {
    #[error(transparent)]
    Service(#[from] congressional::error::Error),
    #[error(transparent)]
    Cache(#[from] congressional_cache::error::Error),
    #[error(transparent)]
    Report(#[from] congressional_report::Error),
    #[error("writing {}", path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error("refresh fills the cache; drop --no-cache")]
    RefreshWithoutCache,
    #[error("give a name to search for")]
    EmptyName,
    #[error("no member matches {0:?}")]
    NoMatch(String),
}

#[derive(Clone, Copy, ValueEnum)]
enum ChamberArg {
    Senate,
    House,
}

impl From<ChamberArg> for Chamber {
    fn from(arg: ChamberArg) -> Self {
        match arg {
            ChamberArg::Senate => Chamber::Senate,
            ChamberArg::House => Chamber::House,
        }
    }
}

fn main() -> ExitCode {
    dotenvy::dotenv().ok();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let cli = Cli::parse();

    if cli.offline && matches!(cli.command, Command::Refresh { .. }) {
        eprintln!("error: refresh needs the network; drop --offline");
        return ExitCode::FAILURE;
    }
    let api_key = if cli.offline {
        None
    } else {
        let Ok(key) = ApiKey::new(std::env::var("CONGRESS_API_KEY").unwrap_or_default()) else {
            eprintln!(
                "error: set CONGRESS_API_KEY (get a key at https://api.congress.gov/sign-up/)"
            );
            return ExitCode::FAILURE;
        };
        Some(key)
    };

    let result =
        open(cli.db, cli.no_cache, api_key).and_then(|mut backend| run(&mut backend, cli.command));
    match result {
        Ok(lines) => write_stdout(&lines),
        Err(e) => {
            eprintln!("error: {e}");
            let mut source = e.source();
            while let Some(cause) = source {
                eprintln!("  caused by: {cause}");
                source = cause.source();
            }
            ExitCode::FAILURE
        }
    }
}

enum Backend {
    Cache(Store),
    Direct(Service),
}

// No key means --offline; clap rejects --offline with --no-cache.
fn open(db: Option<PathBuf>, no_cache: bool, api_key: Option<ApiKey>) -> Result<Backend, CliError> {
    let path = move || match db {
        Some(path) => Ok(path),
        None => db::default_path(),
    };
    let service = api_key.map(|key| Service::new(Client::default(), key));
    Ok(match (service, no_cache) {
        (Some(service), true) => Backend::Direct(service),
        (Some(service), false) => Backend::Cache(Store::online(Db::create(path()?)?, service)),
        (None, _) => Backend::Cache(Store::offline(Db::open_existing(path()?)?)),
    })
}

// Direct answers are as of now; sponsored bills are sorted as the cache sorts them.
impl Backend {
    fn current_members(&mut self) -> Result<Snapshot<Vec<Member>>, CliError> {
        Ok(match self {
            Backend::Cache(store) => store.current_members()?,
            Backend::Direct(service) => now(service.current_members()?),
        })
    }

    fn search(&mut self, query: &NameQuery) -> Result<Snapshot<Vec<Member>>, CliError> {
        Ok(match self {
            Backend::Cache(store) => store.search(query)?,
            Backend::Direct(service) => {
                let mut all = now(service.all_members()?);
                all.value.retain(|member| query.matches(member));
                all
            }
        })
    }

    fn member(&mut self, id: &BioguideId) -> Result<Snapshot<Member>, CliError> {
        Ok(match self {
            Backend::Cache(store) => store.member(id)?,
            Backend::Direct(service) => now(service.member(id)?),
        })
    }

    fn recent_sponsored(&mut self, id: &BioguideId) -> Result<Snapshot<Vec<Bill>>, CliError> {
        Ok(match self {
            Backend::Cache(store) => store.recent_sponsored(id)?,
            Backend::Direct(service) => {
                let mut bills = now(service.sponsored(id)?);
                bills
                    .value
                    .sort_by_cached_key(|bill| (Reverse(bill.introduced), bill.id.to_string()));
                bills
            }
        })
    }

    fn store(&mut self) -> Result<&mut Store, CliError> {
        match self {
            Backend::Cache(store) => Ok(store),
            Backend::Direct(_) => Err(CliError::RefreshWithoutCache),
        }
    }
}

fn now<T>(sourced: Sourced<T>) -> Snapshot<T> {
    Snapshot {
        value: sourced.value,
        as_of: Timestamp::now(),
    }
}

fn write_stdout(lines: &[String]) -> ExitCode {
    let mut stdout = io::stdout().lock();
    for line in lines {
        if let Err(e) = writeln!(stdout, "{line}") {
            if e.kind() == io::ErrorKind::BrokenPipe {
                return ExitCode::SUCCESS;
            }
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

#[derive(Serialize)]
struct MemberList {
    congress: Congress,
    session: u8,
    members: Vec<Member>,
}

fn run(backend: &mut Backend, command: Command) -> Result<Vec<String>, CliError> {
    let mut out = Vec::new();
    match command {
        Command::Refresh {
            what: Refresh::Members,
        } => {
            let count = backend.store()?.refresh_current_members()?;
            out.push(format!("stored {count} current members"));
        }
        Command::Refresh {
            what: Refresh::Member { id },
        } => {
            backend.store()?.refresh_member(&id)?;
            out.push(format!("refreshed {id}"));
        }
        Command::Members { chamber, json } => {
            let chamber = Chamber::from(chamber);
            let all = backend.current_members()?;
            let today = all.as_of.to_zoned(TimeZone::UTC).date();
            let congress = Congress::for_date(today);
            let session = Congress::session_for(today);
            let mut members: Vec<Member> = all
                .value
                .into_iter()
                .filter(|m| m.chamber == chamber)
                .collect();
            members.sort_by(|a, b| {
                (a.state.code(), a.district, &a.name_inverted).cmp(&(
                    b.state.code(),
                    b.district,
                    &b.name_inverted,
                ))
            });
            if json {
                render_json(
                    &mut out,
                    &Snapshot {
                        value: MemberList {
                            congress,
                            session,
                            members,
                        },
                        as_of: all.as_of,
                    },
                );
            } else {
                out.push(format!(
                    "{} Congress, {} session",
                    ordinal(congress.get()),
                    ordinal(session.into())
                ));
                out.push(String::new());
                render_members(&mut out, &members, chamber);
            }
        }
        Command::Search { name, json } => {
            let name = name.join(" ");
            let query = NameQuery::new(&name).ok_or(CliError::EmptyName)?;
            let mut found = backend.search(&query)?;
            if found.value.is_empty() {
                return Err(CliError::NoMatch(name));
            }
            // Current members first, then the most recently serving.
            found.value.sort_by_cached_key(|m| {
                let last = m.terms.last().map(|t| t.end_year.unwrap_or(u16::MAX));
                (
                    Reverse(m.is_current),
                    Reverse(last),
                    m.name_inverted.clone(),
                )
            });
            if json {
                render_json(&mut out, &found);
            } else {
                render_found(&mut out, &found.value);
            }
        }
        Command::Member { id, json } => {
            let member = backend.member(&id)?;
            if json {
                render_json(&mut out, &member);
            } else {
                render_member(&mut out, &member.value);
            }
        }
        Command::Report {
            id,
            output,
            data_only,
        } => {
            let member = backend.member(&id)?;
            let bills = backend.recent_sponsored(&id)?;
            let report = MemberReport::new(&member, &bills, Timestamp::now());
            let (bytes, extension) = if data_only {
                (congressional_report::data_json(&report)?, "json")
            } else {
                (congressional_report::render(&report)?, "pdf")
            };
            let path = output.unwrap_or_else(|| PathBuf::from(format!("{id}.{extension}")));
            if let Err(source) = std::fs::write(&path, bytes) {
                return Err(CliError::Write { path, source });
            }
            out.push(format!("wrote {}", path.display()));
        }
    }
    Ok(out)
}

fn render_json<T: Serialize>(out: &mut Vec<String>, value: &T) {
    out.push(serde_json::to_string_pretty(value).expect("domain types serialize"));
}

fn render_members(out: &mut Vec<String>, members: &[Member], chamber: Chamber) {
    let (header, right, rows): (&[&str], &[usize], Vec<Vec<String>>) = match chamber {
        Chamber::Senate => (
            &["ID", "Name", "State", "Party"],
            &[],
            members
                .iter()
                .map(|m| {
                    vec![
                        m.id.to_string(),
                        m.name.clone(),
                        m.state.code().to_string(),
                        m.party.as_str().to_string(),
                    ]
                })
                .collect(),
        ),
        Chamber::House => (
            &["ID", "Name", "State", "Dist", "Party"],
            &[3],
            members
                .iter()
                .map(|m| {
                    vec![
                        m.id.to_string(),
                        m.name.clone(),
                        m.state.code().to_string(),
                        house_seat_label(m),
                        m.party.as_str().to_string(),
                    ]
                })
                .collect(),
        ),
    };
    render_table(out, header, right, &rows);
}

fn render_found(out: &mut Vec<String>, members: &[Member]) {
    let rows: Vec<Vec<String>> = members
        .iter()
        .map(|m| {
            vec![
                m.id.to_string(),
                m.name.clone(),
                m.state.code().to_string(),
                m.party.as_str().to_string(),
                served(m),
            ]
        })
        .collect();
    render_table(out, &["ID", "Name", "State", "Party", "Served"], &[], &rows);
}

// The latest unbroken run of terms in one chamber, e.g. "Senate 2019–2025".
fn served(m: &Member) -> String {
    let Some(last) = m.terms.last() else {
        return String::new();
    };
    let start = m
        .terms
        .iter()
        .rev()
        .take_while(|t| t.chamber == last.chamber)
        .map(|t| t.start_year)
        .min()
        .unwrap_or(last.start_year);
    let end = match (m.is_current, last.end_year) {
        (true, _) => "present".to_string(),
        (false, Some(end)) => end.to_string(),
        (false, None) => String::new(),
    };
    let chamber = match last.chamber {
        Chamber::House => "House",
        Chamber::Senate => "Senate",
    };
    format!("{chamber} {start}–{end}")
}

fn render_table(out: &mut Vec<String>, header: &[&str], right: &[usize], rows: &[Vec<String>]) {
    let mut widths: Vec<usize> = header.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let format_row = |cells: &mut dyn Iterator<Item = &str>| {
        let cells: Vec<&str> = cells.collect();
        let last = cells.len() - 1;
        cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                if right.contains(&i) {
                    format!("{cell:>width$}", width = widths[i])
                } else if i == last {
                    cell.to_string()
                } else {
                    format!("{cell:<width$}", width = widths[i])
                }
            })
            .collect::<Vec<_>>()
            .join("  ")
    };
    out.push(format_row(&mut header.iter().copied()));
    for row in rows {
        out.push(format_row(&mut row.iter().map(String::as_str)));
    }
}

fn house_seat_label(m: &Member) -> String {
    match (m.district, m.state.house_seat()) {
        (Some(district), _) => district.to_string(),
        (None, HouseSeat::Voting) => "AL".to_string(),
        (None, HouseSeat::Delegate) => "DL".to_string(),
        (None, HouseSeat::ResidentCommissioner) => "RC".to_string(),
    }
}

fn render_member(out: &mut Vec<String>, m: &Member) {
    let mut line = |label: &str, value: &str| out.push(format!("{label:<12} {value}"));
    line("Name:", &m.name);
    line("ID:", m.id.as_ref());
    let party = match m.details.as_ref() {
        Some(d) => format!("{} ({})", m.party.as_str(), d.party_code),
        None => m.party.as_str().to_string(),
    };
    line("Party:", &party);
    line(
        "State:",
        &format!("{} ({})", m.state.name(), m.state.code()),
    );
    let chamber = match m.chamber {
        Chamber::House => "House",
        Chamber::Senate => "Senate",
    };
    line("Chamber:", chamber);
    if m.chamber == Chamber::House {
        match (m.district, m.state.house_seat()) {
            (Some(district), _) => line("District:", &district.to_string()),
            (None, HouseSeat::Voting) => line("District:", "At-large"),
            (None, HouseSeat::Delegate | HouseSeat::ResidentCommissioner) => {}
        }
    }
    line("Current:", if m.is_current { "yes" } else { "no" });
    if let Some(d) = &m.details {
        line("Role:", &d.member_type);
        if let Some(year) = d.birth_year {
            line("Born:", &year.to_string());
        }
        if let Some(url) = &d.official_url {
            line("Website:", url);
        }
        if let Some(office) = &d.office {
            line(
                "Office:",
                &office
                    .address
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            line("Phone:", &office.phone);
        }
        if let Some(count) = d.sponsored_count {
            line("Sponsored:", &count.to_string());
        }
        if let Some(count) = d.cosponsored_count {
            line("Cosponsored:", &count.to_string());
        }
    }
    out.push("Terms:".to_string());
    for t in &m.terms {
        let years = match t.end_year {
            Some(end) => format!("{}–{end}", t.start_year),
            None => format!("{}–", t.start_year),
        };
        let chamber = match t.chamber {
            Chamber::House => "House",
            Chamber::Senate => "Senate",
        };
        let congress = t
            .congress
            .map(|c| format!("  Congress {c}"))
            .unwrap_or_default();
        let line = format!("  {years:<10} {chamber:<7}{congress}");
        out.push(line.trim_end().to_owned());
    }
}

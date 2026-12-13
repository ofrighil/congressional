use std::cmp::Reverse;

use congressional::model::{Bill, Member, Term};
use congressional::service::Snapshot;
use congressional_core::ids::{BioguideId, Chamber, Congress};
use congressional_core::party::Party;
use congressional_core::state::HouseSeat;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde::Serialize;

use crate::Report;

const RECENT_BILLS: usize = 10;

#[derive(Clone, Debug, Serialize)]
pub struct MemberReport {
    pub bioguide_id: BioguideId,
    pub name: String,
    pub honorific: Option<String>,
    pub party: Party,
    pub party_code: Option<String>,
    pub state_code: &'static str,
    pub state_name: &'static str,
    pub chamber: Chamber,
    pub district: Option<u8>,
    pub role: String,
    pub seat: Option<String>,
    pub is_current: bool,
    pub official_url: Option<String>,
    pub office_address: Option<String>,
    pub phone: Option<String>,
    pub service: Vec<Stint>,
    pub sponsored_count: Option<u32>,
    pub cosponsored_count: Option<u32>,
    pub recent_sponsored: Vec<ReportBill>,
    pub as_of: Date,
    pub generated_at: Timestamp,
}

// Consecutive Congresses in one chamber, merged.
#[derive(Clone, Debug, Serialize)]
pub struct Stint {
    pub chamber: Chamber,
    pub start_year: u16,
    pub end_year: Option<u16>,
    pub first_congress: Option<Congress>,
    pub last_congress: Option<Congress>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReportBill {
    pub citation: String,
    pub congress: Congress,
    pub title: Option<String>,
    pub introduced: Date,
    pub policy_area: Option<String>,
    pub latest_action_date: Option<Date>,
    pub latest_action_text: Option<String>,
}

impl MemberReport {
    pub fn new(
        member: &Snapshot<Member>,
        bills: &Snapshot<Vec<Bill>>,
        generated_at: Timestamp,
    ) -> Self {
        let as_of = member.as_of.min(bills.as_of);
        let m = &member.value;
        let details = m.details.as_ref();
        let office = details.and_then(|d| d.office.as_ref());

        let mut recent: Vec<&Bill> = bills.value.iter().collect();
        recent.sort_by_key(|bill| Reverse(bill.introduced));
        recent.truncate(RECENT_BILLS);

        Self {
            bioguide_id: m.id.clone(),
            name: m.name.clone(),
            honorific: details.and_then(|d| d.honorific.clone()),
            party: m.party.clone(),
            party_code: details.map(|d| d.party_code.clone()),
            state_code: m.state.code(),
            state_name: m.state.name(),
            chamber: m.chamber,
            district: m.district,
            role: details.map_or_else(|| role(m).to_owned(), |d| d.member_type.clone()),
            seat: seat(m),
            is_current: m.is_current,
            official_url: details.and_then(|d| d.official_url.clone()),
            office_address: office.map(|o| address(&o.address)),
            phone: office.map(|o| o.phone.clone()),
            service: stints(&m.terms),
            sponsored_count: details.and_then(|d| d.sponsored_count),
            cosponsored_count: details.and_then(|d| d.cosponsored_count),
            recent_sponsored: recent.into_iter().map(ReportBill::from).collect(),
            as_of: as_of.to_zoned(TimeZone::UTC).date(),
            generated_at: Timestamp::from_second(generated_at.as_second()).unwrap_or(generated_at),
        }
    }
}

impl Report for MemberReport {
    const TEMPLATE: &'static str = include_str!("../templates/member.typ");

    fn generated_at(&self) -> Timestamp {
        self.generated_at
    }
}

impl From<&Bill> for ReportBill {
    fn from(bill: &Bill) -> Self {
        Self {
            citation: format!("{} {}", bill.id.kind, bill.id.number),
            congress: bill.id.congress,
            title: bill.title.clone(),
            introduced: bill.introduced,
            policy_area: bill.policy_area.clone(),
            latest_action_date: bill.latest_action.as_ref().map(|(date, _)| *date),
            latest_action_text: bill.latest_action.as_ref().map(|(_, text)| text.clone()),
        }
    }
}

// The API separates address lines with two spaces: "135 Hart Senate Office
// Building  Washington, DC 20510".
fn address(raw: &str) -> String {
    raw.split("  ")
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

// Used only when detail (and so the API's memberType) is missing.
fn role(m: &Member) -> &'static str {
    match (m.chamber, m.state.house_seat()) {
        (Chamber::Senate, _) => "Senator",
        (Chamber::House, HouseSeat::Voting) => "Representative",
        (Chamber::House, HouseSeat::Delegate) => "Delegate",
        (Chamber::House, HouseSeat::ResidentCommissioner) => "Resident Commissioner",
    }
}

fn seat(m: &Member) -> Option<String> {
    match (m.chamber, m.state.house_seat(), m.district) {
        (Chamber::House, HouseSeat::Voting, Some(district)) => Some(format!("District {district}")),
        (Chamber::House, HouseSeat::Voting, None) => Some("At-large".to_owned()),
        _ => None,
    }
}

fn stints(terms: &[Term]) -> Vec<Stint> {
    let mut stints: Vec<Stint> = Vec::new();
    for term in terms {
        if let Some(last) = stints.last_mut()
            && last.chamber == term.chamber
            && let (Some(previous), Some(next)) = (last.last_congress, term.congress)
            && next.get() == previous.get() + 1
        {
            last.last_congress = term.congress;
            last.end_year = term.end_year;
            continue;
        }
        stints.push(Stint {
            chamber: term.chamber,
            start_year: term.start_year,
            end_year: term.end_year,
            first_congress: term.congress,
            last_congress: term.congress,
        });
    }
    stints
}

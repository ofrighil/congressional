use std::collections::HashSet;
use std::fmt::Display;
use std::str::FromStr;

use congressional::model::{Bill, Member, MemberDetails, ModelError, Office, Term};
use congressional::service::Raw;
use congressional_core::ids::{BillId, BioguideId, Chamber, Congress};
use congressional_core::party::Party;
use congressional_core::state::State;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Db, Stored};
use crate::error::{Error, Result};

pub struct Writer<'a> {
    conn: &'a Connection,
}

impl<'a> Writer<'a> {
    pub(super) fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn put_raw(&self, raw: &Raw, now: Timestamp) -> Result<()> {
        self.conn.execute(
            "INSERT INTO http_cache (url, status, fetched_at, body)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (url) DO UPDATE SET
               status = excluded.status,
               etag = NULL,
               last_modified = NULL,
               fetched_at = excluded.fetched_at,
               body = excluded.body",
            params![raw.url, raw.status, now.as_second(), raw.body],
        )?;
        Ok(())
    }

    pub fn set_collection(&self, key: &str, now: Timestamp) -> Result<()> {
        self.conn.execute(
            "INSERT INTO collections (key, fetched_at) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET fetched_at = excluded.fetched_at",
            params![key, now.as_second()],
        )?;
        Ok(())
    }

    pub fn upsert_member_from_list(&self, member: &Member, now: Timestamp) -> Result<()> {
        self.conn.execute(
            "INSERT INTO members (
               bioguide_id, name, name_inverted, party_name, state_code, district,
               chamber, image_url, is_current, left_office_detected_at, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, NULL, ?9)
             ON CONFLICT (bioguide_id) DO UPDATE SET
               name = CASE WHEN detail_fetched_at IS NULL THEN excluded.name ELSE name END,
               name_inverted = excluded.name_inverted,
               party_name = excluded.party_name,
               state_code = excluded.state_code,
               district = excluded.district,
               chamber = excluded.chamber,
               image_url = excluded.image_url,
               is_current = 1,
               left_office_detected_at = NULL,
               fetched_at = excluded.fetched_at",
            params![
                member.id.as_ref(),
                member.name,
                member.name_inverted,
                member.party.as_str(),
                member.state.code(),
                member.district,
                member.chamber.as_str(),
                member.image_url,
                now.as_second(),
            ],
        )?;
        let has_detail: bool = self.conn.query_row(
            "SELECT detail_fetched_at IS NOT NULL FROM members WHERE bioguide_id = ?1",
            [member.id.as_ref()],
            |row| row.get(0),
        )?;
        if !has_detail {
            self.replace_terms(member)?;
        }
        Ok(())
    }

    // From the all-members list: adds members the cache doesn't have and never
    // touches an existing row. Returns whether the member was added.
    pub fn insert_member_from_list(&self, member: &Member, now: Timestamp) -> Result<bool> {
        let added = self.conn.execute(
            "INSERT INTO members (
               bioguide_id, name, name_inverted, party_name, state_code, district,
               chamber, image_url, is_current, left_office_detected_at, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10)
             ON CONFLICT (bioguide_id) DO NOTHING",
            params![
                member.id.as_ref(),
                member.name,
                member.name_inverted,
                member.party.as_str(),
                member.state.code(),
                member.district,
                member.chamber.as_str(),
                member.image_url,
                member.is_current,
                now.as_second(),
            ],
        )? == 1;
        if added {
            self.replace_terms(member)?;
        }
        Ok(added)
    }

    pub fn upsert_member_detail(&self, member: &Member, now: Timestamp) -> Result<()> {
        let details = member.details.as_ref().ok_or_else(|| {
            congressional::error::Error::from(ModelError::Missing {
                member: member.id.clone(),
                field: "details",
            })
        })?;
        let office = details.office.as_ref();
        // On an existing row, is_current and left_office_detected_at belong to
        // the current-member refresh and are left alone.
        self.conn.execute(
            "INSERT INTO members (
               bioguide_id, name, name_inverted, party_name, state_code, district,
               chamber, image_url, honorific, party_code, member_type, birth_year,
               official_url, office_address, phone, sponsored_count, cosponsored_count,
               is_current, left_office_detected_at, detail_fetched_at, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                     ?16, ?17, ?18, NULL, ?19, ?19)
             ON CONFLICT (bioguide_id) DO UPDATE SET
               name = excluded.name,
               name_inverted = excluded.name_inverted,
               party_name = excluded.party_name,
               state_code = excluded.state_code,
               district = excluded.district,
               chamber = excluded.chamber,
               image_url = excluded.image_url,
               honorific = excluded.honorific,
               party_code = excluded.party_code,
               member_type = excluded.member_type,
               birth_year = excluded.birth_year,
               official_url = excluded.official_url,
               office_address = excluded.office_address,
               phone = excluded.phone,
               sponsored_count = excluded.sponsored_count,
               cosponsored_count = excluded.cosponsored_count,
               detail_fetched_at = excluded.detail_fetched_at,
               fetched_at = excluded.fetched_at",
            params![
                member.id.as_ref(),
                member.name,
                member.name_inverted,
                member.party.as_str(),
                member.state.code(),
                member.district,
                member.chamber.as_str(),
                member.image_url,
                details.honorific,
                details.party_code,
                details.member_type,
                details.birth_year,
                details.official_url,
                office.map(|o| &o.address),
                office.map(|o| &o.phone),
                details.sponsored_count,
                details.cosponsored_count,
                member.is_current,
                now.as_second(),
            ],
        )?;
        self.replace_terms(member)
    }

    fn replace_terms(&self, member: &Member) -> Result<()> {
        let id = member.id.as_ref();
        self.conn
            .execute("DELETE FROM member_terms WHERE bioguide_id = ?1", [id])?;
        let mut insert = self.conn.prepare_cached(
            "INSERT INTO member_terms (bioguide_id, seq, chamber, congress, start_year, end_year)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?;
        for (seq, term) in (0u32..).zip(&member.terms) {
            insert.execute(params![
                id,
                seq,
                term.chamber.as_str(),
                term.congress.map(Congress::get),
                term.start_year,
                term.end_year,
            ])?;
        }
        Ok(())
    }

    pub fn mark_absent_not_current(&self, present: &[BioguideId], now: Timestamp) -> Result<usize> {
        let present: HashSet<&str> = present.iter().map(AsRef::as_ref).collect();
        let current: Vec<String> = self
            .conn
            .prepare("SELECT bioguide_id FROM members WHERE is_current = 1")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut update = self.conn.prepare(
            "UPDATE members SET is_current = 0, left_office_detected_at = ?2
             WHERE bioguide_id = ?1",
        )?;
        let mut marked = 0;
        for id in current.iter().filter(|id| !present.contains(id.as_str())) {
            update.execute(params![id, now.as_second()])?;
            marked += 1;
        }
        Ok(marked)
    }

    pub fn upsert_bill(&self, bill: &Bill, now: Timestamp) -> Result<()> {
        let action = bill.latest_action.as_ref();
        self.conn.execute(
            "INSERT INTO bills (
               bill_key, congress, bill_type, number, title, introduced, policy_area,
               latest_action_date, latest_action_text, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (bill_key) DO UPDATE SET
               title = excluded.title,
               introduced = excluded.introduced,
               policy_area = excluded.policy_area,
               latest_action_date = excluded.latest_action_date,
               latest_action_text = excluded.latest_action_text,
               fetched_at = excluded.fetched_at",
            params![
                bill.id.to_string(),
                bill.id.congress.get(),
                bill.id.kind.as_path(),
                bill.id.number,
                bill.title,
                bill.introduced.to_string(),
                bill.policy_area,
                action.map(|(date, _)| date.to_string()),
                action.map(|(_, text)| text),
                now.as_second(),
            ],
        )?;
        Ok(())
    }

    pub fn replace_sponsored(&self, id: &BioguideId, bills: &[BillId]) -> Result<()> {
        self.conn.execute(
            "DELETE FROM sponsorships WHERE bioguide_id = ?1 AND kind = 'sponsor'",
            [id.as_ref()],
        )?;
        let mut insert = self.conn.prepare_cached(
            "INSERT INTO sponsorships (bioguide_id, bill_key, kind) VALUES (?1, ?2, 'sponsor')
             ON CONFLICT DO NOTHING",
        )?;
        for bill in bills {
            insert.execute(params![id.as_ref(), bill.to_string()])?;
        }
        Ok(())
    }
}

const MEMBER_COLUMNS: &str = "
    bioguide_id, name, name_inverted, party_name, state_code, district, chamber,
    image_url, honorific, party_code, member_type, birth_year, official_url,
    office_address, phone, sponsored_count, cosponsored_count, is_current,
    detail_fetched_at, fetched_at";

impl Db {
    pub fn member(&self, id: &BioguideId) -> Result<Option<Stored<Member>>> {
        let row = self
            .conn
            .query_row(
                &format!("SELECT {MEMBER_COLUMNS} FROM members WHERE bioguide_id = ?1"),
                [id.as_ref()],
                MemberRow::read,
            )
            .optional()?;
        row.map(|row| self.stored_member(row)).transpose()
    }

    pub fn members(&self, current_only: bool) -> Result<Vec<Stored<Member>>> {
        let rows: Vec<MemberRow> = self
            .conn
            .prepare(&format!(
                "SELECT {MEMBER_COLUMNS} FROM members
                 WHERE is_current = 1 OR NOT ?1
                 ORDER BY bioguide_id"
            ))?
            .query_map([current_only], MemberRow::read)?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|row| self.stored_member(row))
            .collect()
    }

    pub fn collection(&self, key: &str) -> Result<Option<Timestamp>> {
        let secs: Option<i64> = self
            .conn
            .query_row(
                "SELECT fetched_at FROM collections WHERE key = ?1",
                [key],
                |row| row.get(0),
            )
            .optional()?;
        let ctx = Ctx {
            table: "collections",
            key,
        };
        secs.map(|s| ctx.time("fetched_at", s)).transpose()
    }

    pub fn recent_sponsored(&self, id: &BioguideId) -> Result<Vec<Bill>> {
        let mut stmt = self.conn.prepare(
            "SELECT b.bill_key, b.title, b.introduced, b.policy_area,
                    b.latest_action_date, b.latest_action_text
             FROM sponsorships s JOIN bills b USING (bill_key)
             WHERE s.bioguide_id = ?1 AND s.kind = 'sponsor'
             ORDER BY b.introduced DESC, b.bill_key",
        )?;
        let rows: Vec<BillRow> = stmt
            .query_map([id.as_ref()], |row| {
                Ok(BillRow {
                    key: row.get(0)?,
                    title: row.get(1)?,
                    introduced: row.get(2)?,
                    policy_area: row.get(3)?,
                    action_date: row.get(4)?,
                    action_text: row.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter().map(BillRow::into_bill).collect()
    }

    fn stored_member(&self, row: MemberRow) -> Result<Stored<Member>> {
        let terms = self.terms(&row.id)?;
        row.into_stored(terms)
    }

    fn terms(&self, id: &str) -> Result<Vec<Term>> {
        let ctx = Ctx {
            table: "member_terms",
            key: id,
        };
        let mut stmt = self.conn.prepare_cached(
            "SELECT chamber, congress, start_year, end_year FROM member_terms
             WHERE bioguide_id = ?1 ORDER BY seq",
        )?;
        let rows: Vec<(String, Option<i64>, i64, Option<i64>)> = stmt
            .query_map([id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(chamber, congress, start_year, end_year)| {
                Ok(Term {
                    chamber: ctx.parse::<Chamber>("chamber", &chamber)?,
                    congress: congress.map(|c| ctx.congress(c)).transpose()?,
                    start_year: ctx.int("start_year", start_year)?,
                    end_year: ctx.opt_int("end_year", end_year)?,
                })
            })
            .collect()
    }
}

struct MemberRow {
    id: String,
    name: String,
    name_inverted: String,
    party_name: String,
    state_code: String,
    district: Option<i64>,
    chamber: String,
    image_url: Option<String>,
    honorific: Option<String>,
    party_code: Option<String>,
    member_type: Option<String>,
    birth_year: Option<i64>,
    official_url: Option<String>,
    office_address: Option<String>,
    phone: Option<String>,
    sponsored_count: Option<i64>,
    cosponsored_count: Option<i64>,
    is_current: bool,
    detail_fetched_at: Option<i64>,
    fetched_at: i64,
}

impl MemberRow {
    fn read(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            name_inverted: row.get(2)?,
            party_name: row.get(3)?,
            state_code: row.get(4)?,
            district: row.get(5)?,
            chamber: row.get(6)?,
            image_url: row.get(7)?,
            honorific: row.get(8)?,
            party_code: row.get(9)?,
            member_type: row.get(10)?,
            birth_year: row.get(11)?,
            official_url: row.get(12)?,
            office_address: row.get(13)?,
            phone: row.get(14)?,
            sponsored_count: row.get(15)?,
            cosponsored_count: row.get(16)?,
            is_current: row.get(17)?,
            detail_fetched_at: row.get(18)?,
            fetched_at: row.get(19)?,
        })
    }

    fn into_stored(self, terms: Vec<Term>) -> Result<Stored<Member>> {
        let ctx = Ctx {
            table: "members",
            key: &self.id,
        };
        let detail_fetched_at = self
            .detail_fetched_at
            .map(|s| ctx.time("detail_fetched_at", s))
            .transpose()?;
        let details = match detail_fetched_at {
            None => None,
            Some(_) => Some(MemberDetails {
                honorific: self.honorific,
                party_code: self
                    .party_code
                    .ok_or_else(|| ctx.corrupt("detail row without party_code"))?,
                member_type: self
                    .member_type
                    .ok_or_else(|| ctx.corrupt("detail row without member_type"))?,
                birth_year: ctx.opt_int("birth_year", self.birth_year)?,
                official_url: self.official_url,
                office: match (self.office_address, self.phone) {
                    (Some(address), Some(phone)) => Some(Office { address, phone }),
                    (None, None) => None,
                    _ => {
                        return Err(
                            ctx.corrupt("office address without phone, or phone without address")
                        );
                    }
                },
                sponsored_count: ctx.opt_int("sponsored_count", self.sponsored_count)?,
                cosponsored_count: ctx.opt_int("cosponsored_count", self.cosponsored_count)?,
            }),
        };
        let Ok(party) = self.party_name.parse::<Party>();
        let member = Member {
            id: ctx.parse::<BioguideId>("bioguide_id", &self.id)?,
            name: self.name,
            name_inverted: self.name_inverted,
            party,
            state: ctx.parse::<State>("state_code", &self.state_code)?,
            district: ctx.opt_int("district", self.district)?,
            chamber: ctx.parse::<Chamber>("chamber", &self.chamber)?,
            image_url: self.image_url,
            terms,
            is_current: self.is_current,
            details,
        };
        Ok(Stored {
            value: member,
            fetched_at: ctx.time("fetched_at", self.fetched_at)?,
            detail_fetched_at,
        })
    }
}

struct BillRow {
    key: String,
    title: Option<String>,
    introduced: String,
    policy_area: Option<String>,
    action_date: Option<String>,
    action_text: Option<String>,
}

impl BillRow {
    fn into_bill(self) -> Result<Bill> {
        let ctx = Ctx {
            table: "bills",
            key: &self.key,
        };
        let latest_action = match (self.action_date, self.action_text) {
            (Some(date), Some(text)) => {
                Some((ctx.parse::<Date>("latest_action_date", &date)?, text))
            }
            (None, None) => None,
            _ => return Err(ctx.corrupt("latest action date without text, or text without date")),
        };
        Ok(Bill {
            id: ctx.parse::<BillId>("bill_key", &self.key)?,
            title: self.title,
            introduced: ctx.parse::<Date>("introduced", &self.introduced)?,
            policy_area: self.policy_area,
            latest_action,
        })
    }
}

// Where a stored value came from, for Error::Corrupt.
struct Ctx<'a> {
    table: &'static str,
    key: &'a str,
}

impl Ctx<'_> {
    fn corrupt(&self, detail: impl Display) -> Error {
        Error::Corrupt {
            table: self.table,
            key: self.key.to_owned(),
            detail: detail.to_string(),
        }
    }

    fn parse<T>(&self, column: &str, s: &str) -> Result<T>
    where
        T: FromStr,
        T::Err: Display,
    {
        s.parse()
            .map_err(|e| self.corrupt(format!("{column} {s:?}: {e}")))
    }

    fn int<T: TryFrom<i64>>(&self, column: &str, n: i64) -> Result<T> {
        T::try_from(n).map_err(|_| self.corrupt(format!("{column} out of range: {n}")))
    }

    fn opt_int<T: TryFrom<i64>>(&self, column: &str, n: Option<i64>) -> Result<Option<T>> {
        n.map(|n| self.int(column, n)).transpose()
    }

    fn congress(&self, n: i64) -> Result<Congress> {
        Congress::new(self.int("congress", n)?)
            .ok_or_else(|| self.corrupt(format!("congress out of range: {n}")))
    }

    fn time(&self, column: &str, secs: i64) -> Result<Timestamp> {
        Timestamp::from_second(secs).map_err(|e| self.corrupt(format!("{column} {secs}: {e}")))
    }
}

use congressional::model::{Bill, Member, NameQuery};
use congressional::service::{Service, Snapshot, Source};
use congressional_core::ids::BioguideId;
use jiff::{SignedDuration, Timestamp};
use log::debug;

use crate::db::Db;
use crate::error::{Error, Result};

const MEMBERS_TTL: SignedDuration = SignedDuration::from_hours(7 * 24);
const DEFAULT_TTL: SignedDuration = SignedDuration::from_hours(24);
const CURRENT_MEMBERS: &str = "members:current";
const ALL_MEMBERS: &str = "members:all";

pub struct Store<S = Service> {
    db: Db,
    source: Option<S>,
}

impl<S: Source> Store<S> {
    pub fn online(db: Db, source: S) -> Self {
        Self {
            db,
            source: Some(source),
        }
    }

    pub fn offline(db: Db) -> Self {
        Self { db, source: None }
    }

    pub fn current_members(&mut self) -> Result<Snapshot<Vec<Member>>> {
        let now = now();
        let cached = self.db.collection(CURRENT_MEMBERS)?;
        let as_of = match self.cache_hit("current members", cached, MEMBERS_TTL, now)? {
            Some(at) => at,
            None => {
                self.store_current_members(now)?;
                now
            }
        };
        let members = self.db.members(true)?;
        Ok(Snapshot {
            value: members.into_iter().map(|stored| stored.value).collect(),
            as_of,
        })
    }

    // Searches every member, current or not. The current list is refreshed first,
    // so members already cached keep their is_current and the all-members list
    // only adds the rest.
    pub fn search(&mut self, query: &NameQuery) -> Result<Snapshot<Vec<Member>>> {
        let now = now();
        let cached = self.db.collection(CURRENT_MEMBERS)?;
        let current_at = match self.cache_hit("current members", cached, MEMBERS_TTL, now)? {
            Some(at) => at,
            None => {
                self.store_current_members(now)?;
                now
            }
        };
        let cached = self.db.collection(ALL_MEMBERS)?;
        let all_at = match self.cache_hit("all members", cached, MEMBERS_TTL, now)? {
            Some(at) => at,
            None => {
                self.store_all_members(now)?;
                now
            }
        };
        let members = self.db.members(false)?;
        Ok(Snapshot {
            value: members
                .into_iter()
                .map(|stored| stored.value)
                .filter(|member| query.matches(member))
                .collect(),
            as_of: current_at.min(all_at),
        })
    }

    pub fn member(&mut self, id: &BioguideId) -> Result<Snapshot<Member>> {
        let now = now();
        let what = format!("member {id}");
        let mut stored = self.db.member(id)?;
        // Online, only detail counts as cached; offline, a list-only row will do.
        let at = stored.as_ref().and_then(|s| match self.source {
            Some(_) => s.detail_fetched_at,
            None => Some(s.detail_fetched_at.unwrap_or(s.fetched_at)),
        });
        if self.cache_hit(&what, at, DEFAULT_TTL, now)?.is_none() {
            self.store_member(id, now)?;
            stored = self.db.member(id)?;
        }
        let stored = stored.ok_or(Error::NotFound { what })?;
        Ok(Snapshot {
            as_of: stored.detail_fetched_at.unwrap_or(stored.fetched_at),
            value: stored.value,
        })
    }

    pub fn recent_sponsored(&mut self, id: &BioguideId) -> Result<Snapshot<Vec<Bill>>> {
        let now = now();
        let what = format!("sponsored bills of {id}");
        let cached = self.db.collection(&sponsored_key(id))?;
        let as_of = match self.cache_hit(&what, cached, DEFAULT_TTL, now)? {
            Some(at) => at,
            None => {
                self.store_sponsored(id, now)?;
                now
            }
        };
        Ok(Snapshot {
            value: self.db.recent_sponsored(id)?,
            as_of,
        })
    }

    pub fn refresh_current_members(&mut self) -> Result<usize> {
        self.store_current_members(now())
    }

    pub fn refresh_member(&mut self, id: &BioguideId) -> Result<()> {
        let now = now();
        self.store_member(id, now)?;
        self.store_sponsored(id, now)
    }

    // Some(fetched_at) to serve from the cache, None to fetch.
    fn cache_hit(
        &self,
        what: &str,
        fetched_at: Option<Timestamp>,
        ttl: SignedDuration,
        now: Timestamp,
    ) -> Result<Option<Timestamp>> {
        let Some(at) = fetched_at else {
            if self.source.is_none() {
                return Err(Error::NotFound {
                    what: what.to_owned(),
                });
            }
            debug!("{what}: not cached");
            return Ok(None);
        };
        let age = SignedDuration::from_secs(now.duration_since(at).as_secs());
        if self.source.is_none() || age < ttl {
            debug!("{what}: cached, {age:#} old");
            Ok(Some(at))
        } else {
            debug!("{what}: stale, {age:#} old");
            Ok(None)
        }
    }

    fn store_current_members(&mut self, now: Timestamp) -> Result<usize> {
        let source = self.source.as_mut().ok_or(Error::Offline)?;
        let sourced = source.current_members()?;
        let members = &sourced.value;
        let present: Vec<BioguideId> = members.iter().map(|m| m.id.clone()).collect();
        self.db.write(|w| {
            for raw in &sourced.raw {
                w.put_raw(raw, now)?;
            }
            for member in members {
                w.upsert_member_from_list(member, now)?;
            }
            let departed = w.mark_absent_not_current(&present, now)?;
            debug!("{departed} members no longer current");
            w.set_collection(CURRENT_MEMBERS, now)?;
            Ok(members.len())
        })
    }

    fn store_all_members(&mut self, now: Timestamp) -> Result<usize> {
        let source = self.source.as_mut().ok_or(Error::Offline)?;
        let sourced = source.all_members()?;
        self.db.write(|w| {
            for raw in &sourced.raw {
                w.put_raw(raw, now)?;
            }
            let mut added = 0;
            for member in &sourced.value {
                added += usize::from(w.insert_member_from_list(member, now)?);
            }
            debug!(
                "{added} of {} members added to the cache",
                sourced.value.len()
            );
            w.set_collection(ALL_MEMBERS, now)?;
            Ok(added)
        })
    }

    fn store_member(&mut self, id: &BioguideId, now: Timestamp) -> Result<()> {
        let source = self.source.as_mut().ok_or(Error::Offline)?;
        let sourced = source.member(id)?;
        self.db.write(|w| {
            for raw in &sourced.raw {
                w.put_raw(raw, now)?;
            }
            w.upsert_member_detail(&sourced.value, now)
        })
    }

    fn store_sponsored(&mut self, id: &BioguideId, now: Timestamp) -> Result<()> {
        let source = self.source.as_mut().ok_or(Error::Offline)?;
        let sourced = source.sponsored(id)?;
        let ids: Vec<_> = sourced.value.iter().map(|bill| bill.id).collect();
        self.db.write(|w| {
            for raw in &sourced.raw {
                w.put_raw(raw, now)?;
            }
            for bill in &sourced.value {
                w.upsert_bill(bill, now)?;
            }
            w.replace_sponsored(id, &ids)?;
            w.set_collection(&sponsored_key(id), now)
        })
    }
}

// Whole seconds, as stored, so a fresh answer and a cached one carry the same as_of.
fn now() -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second()).expect("a valid timestamp's own seconds")
}

fn sponsored_key(id: &BioguideId) -> String {
    format!("sponsored:{id}")
}

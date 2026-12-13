use congressional_core::api::member;
use congressional_core::http::ApiKey;
use congressional_core::ids::BioguideId;
use congressional_core::page::Page;
use jiff::Timestamp;
use log::debug;
use serde::Serialize;

use crate::client::{Client, Fetched};
use crate::error::Result;
use crate::model::{Bill, Member};

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot<T> {
    pub value: T,
    pub as_of: Timestamp,
}

// A raw response as received, keyed by its canonical (key-free) URL.
#[derive(Clone, Debug)]
pub struct Raw {
    pub url: String,
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Sourced<T> {
    pub value: T,
    pub raw: Vec<Raw>,
}

pub trait Source {
    fn current_members(&mut self) -> Result<Sourced<Vec<Member>>>;
    // Every member, current or not; is_current follows the model's rule.
    fn all_members(&mut self) -> Result<Sourced<Vec<Member>>>;
    fn member(&mut self, id: &BioguideId) -> Result<Sourced<Member>>;
    fn sponsored(&mut self, id: &BioguideId) -> Result<Sourced<Vec<Bill>>>;
}

pub struct Service {
    client: Client,
    api_key: ApiKey,
}

impl Service {
    pub fn new(client: Client, api_key: ApiKey) -> Self {
        Self { client, api_key }
    }

    fn list_members(&mut self, current_member: bool) -> Result<Sourced<Vec<Member>>> {
        let list = member::List {
            current_member,
            page: Page::default(),
        };
        let pages = self.client.fetch_all(&self.api_key, &list)?;
        let (pages, raw): (Vec<_>, Vec<_>) = pages.into_iter().map(split).unzip();
        let members = pages
            .iter()
            .flat_map(|page| &page.members)
            .map(Member::from_list)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(Sourced {
            value: members,
            raw,
        })
    }
}

impl Source for Service {
    fn current_members(&mut self) -> Result<Sourced<Vec<Member>>> {
        let Sourced { value, raw } = self.list_members(true)?;
        let members = value
            .into_iter()
            .filter(|m| {
                if !m.is_current {
                    debug!("{}: listed as current, but their last term has ended", m.id);
                }
                m.is_current
            })
            .collect();
        Ok(Sourced {
            value: members,
            raw,
        })
    }

    fn all_members(&mut self) -> Result<Sourced<Vec<Member>>> {
        self.list_members(false)
    }

    fn member(&mut self, id: &BioguideId) -> Result<Sourced<Member>> {
        let (response, raw) = split(self.client.fetch(&self.api_key, &member::Get(id.clone()))?);
        Ok(Sourced {
            value: Member::from_detail(&response.member)?,
            raw: vec![raw],
        })
    }

    fn sponsored(&mut self, id: &BioguideId) -> Result<Sourced<Vec<Bill>>> {
        let endpoint = member::SponsoredLegislation {
            id: id.clone(),
            page: Page::default(),
        };
        let (response, raw) = split(self.client.fetch(&self.api_key, &endpoint)?);
        let items = &response.sponsored_legislation;
        let bills: Vec<Bill> = items
            .iter()
            .filter_map(|item| {
                let bill = Bill::from_sponsored(item);
                if bill.is_none() {
                    debug!("skipping non-bill sponsored item {}", item.url);
                }
                bill
            })
            .collect();
        debug!(
            "{id}: {} of {} sponsored items are bills",
            bills.len(),
            items.len()
        );
        Ok(Sourced {
            value: bills,
            raw: vec![raw],
        })
    }
}

fn split<T>(fetched: Fetched<T>) -> (T, Raw) {
    let Fetched {
        url,
        status,
        body,
        value,
    } = fetched;
    (value, Raw { url, status, body })
}

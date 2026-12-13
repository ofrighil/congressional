use congressional_core::api::member::{MemberDetail, MemberItem, SponsoredItem};
use congressional_core::ids::{BillId, BioguideId, Chamber, Congress, IdError};
use congressional_core::name::Name;
use congressional_core::party::Party;
use congressional_core::state::{State, StateError};
use jiff::civil::Date;
use serde::{Serialize, Serializer};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error(transparent)]
    Id(#[from] IdError),
    #[error("member {member}: {source}")]
    State {
        member: BioguideId,
        source: StateError,
    },
    #[error("member {member}: {source}")]
    Chamber { member: BioguideId, source: IdError },
    #[error("member {member} has no {field}")]
    Missing {
        member: BioguideId,
        field: &'static str,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Member {
    pub id: BioguideId,
    pub name: String,
    pub name_inverted: String,
    pub party: Party,
    pub state: State,
    pub district: Option<u8>,
    pub chamber: Chamber,
    pub image_url: Option<String>,
    pub terms: Vec<Term>,
    pub is_current: bool,
    pub details: Option<MemberDetails>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MemberDetails {
    pub honorific: Option<String>,
    pub party_code: String,
    pub member_type: String,
    pub birth_year: Option<u16>,
    pub official_url: Option<String>,
    pub office: Option<Office>,
    pub sponsored_count: Option<u32>,
    pub cosponsored_count: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Office {
    pub address: String,
    pub phone: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Term {
    pub chamber: Chamber,
    pub congress: Option<Congress>,
    pub start_year: u16,
    pub end_year: Option<u16>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Bill {
    #[serde(serialize_with = "serialize_bill_id")]
    pub id: BillId,
    pub title: Option<String>,
    pub introduced: Date,
    pub policy_area: Option<String>,
    #[serde(serialize_with = "serialize_latest_action")]
    pub latest_action: Option<(Date, String)>,
}

// As the cache key, e.g. "118-hr-1234".
fn serialize_bill_id<S: Serializer>(id: &BillId, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(id)
}

fn serialize_latest_action<S: Serializer>(
    action: &Option<(Date, String)>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    #[derive(Serialize)]
    struct LatestAction<'a> {
        date: Date,
        text: &'a str,
    }
    action
        .as_ref()
        .map(|(date, text)| LatestAction { date: *date, text })
        .serialize(serializer)
}

impl Member {
    pub fn from_list(item: &MemberItem) -> Result<Self, ModelError> {
        let id: BioguideId = item.bioguide_id.parse()?;
        let terms = item
            .terms
            .item
            .iter()
            .map(|t| {
                Ok(Term {
                    chamber: parse_chamber(&id, &t.chamber)?,
                    congress: None,
                    start_year: t.start_year,
                    end_year: t.end_year,
                })
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let latest = latest(&id, &terms)?;
        let chamber = latest.chamber;
        // The current list can include a member whose last term has ended.
        let is_current = latest.end_year.is_none();
        let state = parse_state(&id, &item.state)?;
        let name = item
            .name
            .parse::<Name>()
            .map_or_else(|_| item.name.clone(), |name| name.to_string());
        let Ok(party) = item.party_name.parse::<Party>();

        Ok(Self {
            id,
            name,
            name_inverted: item.name.clone(),
            party,
            state,
            district: item.district,
            chamber,
            image_url: item.depiction.as_ref().and_then(|d| d.image_url.clone()),
            terms,
            is_current,
            details: None,
        })
    }

    pub fn from_detail(detail: &MemberDetail) -> Result<Self, ModelError> {
        let id: BioguideId = detail.bioguide_id.parse()?;
        let terms = detail
            .terms
            .iter()
            .map(|t| {
                Ok(Term {
                    chamber: parse_chamber(&id, &t.chamber)?,
                    congress: Some(t.congress),
                    start_year: t.start_year,
                    end_year: t.end_year,
                })
            })
            .collect::<Result<Vec<_>, ModelError>>()?;
        let latest = latest(&id, &terms)?;
        let chamber = latest.chamber;
        let is_current = detail.current_member && latest.end_year.is_none();
        let member_type = detail
            .terms
            .last()
            .map(|t| t.member_type.clone())
            .ok_or_else(|| missing(&id, "terms"))?;
        let state = parse_state(&id, &detail.state)?;
        // partyHistory isn't ordered; the current entry is the open-ended one.
        let current_party = detail
            .party_history
            .iter()
            .max_by_key(|p| (p.end_year.is_none(), p.start_year))
            .ok_or_else(|| missing(&id, "party history"))?;
        let Ok(party) = current_party.party_name.parse::<Party>();

        Ok(Self {
            id,
            name: detail.direct_order_name.clone(),
            name_inverted: detail.inverted_order_name.clone(),
            party,
            state,
            district: detail.district,
            chamber,
            image_url: detail.depiction.as_ref().and_then(|d| d.image_url.clone()),
            terms,
            is_current,
            details: Some(MemberDetails {
                honorific: detail.honorific_name.clone(),
                party_code: current_party.party_abbreviation.clone(),
                member_type,
                birth_year: detail.birth_year.as_deref().and_then(|y| y.parse().ok()),
                official_url: detail.official_website_url.clone(),
                office: detail.address_information.as_ref().map(|a| Office {
                    address: a.office_address.clone(),
                    phone: a.phone_number.clone(),
                }),
                sponsored_count: detail.sponsored_legislation.as_ref().map(|c| c.count),
                cosponsored_count: detail.cosponsored_legislation.as_ref().map(|c| c.count),
            }),
        })
    }
}

// Every word of the query must appear in the member's name, ignoring case and accents.
#[derive(Clone, Debug)]
pub struct NameQuery {
    words: Vec<String>,
}

impl NameQuery {
    pub fn new(query: &str) -> Option<Self> {
        let words: Vec<String> = fold(query).split_whitespace().map(str::to_owned).collect();
        (!words.is_empty()).then_some(Self { words })
    }

    pub fn matches(&self, member: &Member) -> bool {
        let name = fold(&format!("{} {}", member.name, member.name_inverted));
        self.words.iter().all(|word| name.contains(word.as_str()))
    }
}

fn fold(s: &str) -> String {
    s.nfd()
        .filter(|&c| !is_combining_mark(c))
        .flat_map(char::to_lowercase)
        .collect()
}

impl Bill {
    pub fn from_sponsored(item: &SponsoredItem) -> Option<Self> {
        let kind = item.kind?;
        let number = item.number.as_deref()?.parse().ok()?;
        Some(Self {
            id: BillId {
                congress: item.congress,
                kind,
                number,
            },
            title: item.title.clone(),
            introduced: item.introduced_date,
            policy_area: item.policy_area.as_ref().and_then(|p| p.name.clone()),
            latest_action: item
                .latest_action
                .as_ref()
                .map(|a| (a.action_date, a.text.clone())),
        })
    }
}

fn parse_chamber(member: &BioguideId, s: &str) -> Result<Chamber, ModelError> {
    s.parse().map_err(|source| ModelError::Chamber {
        member: member.clone(),
        source,
    })
}

fn parse_state(member: &BioguideId, s: &str) -> Result<State, ModelError> {
    s.parse().map_err(|source| ModelError::State {
        member: member.clone(),
        source,
    })
}

fn latest<'a>(member: &BioguideId, terms: &'a [Term]) -> Result<&'a Term, ModelError> {
    terms.last().ok_or_else(|| missing(member, "terms"))
}

fn missing(member: &BioguideId, field: &'static str) -> ModelError {
    ModelError::Missing {
        member: member.clone(),
        field,
    }
}

pub fn ordinal(n: u16) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

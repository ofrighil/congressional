use std::fmt;
use std::str::FromStr;

use jiff::civil::Date;
use serde::{Deserialize, Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum IdError {
    #[error("invalid bioguide ID {0:?}: expected one uppercase letter followed by six digits")]
    Bioguide(String),
    #[error("invalid bill type {0:?}")]
    BillType(String),
    #[error("invalid bill ID {0:?}: expected <congress>-<type>-<number>")]
    BillId(String),
    #[error("invalid congress {0}: must be at least 1")]
    Congress(u16),
    #[error("invalid chamber {0:?}")]
    Chamber(String),
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct BioguideId(String);

impl fmt::Display for BioguideId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for BioguideId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let b = s.as_bytes();
        let valid =
            b.len() == 7 && b[0].is_ascii_uppercase() && b[1..].iter().all(u8::is_ascii_digit);
        if valid {
            Ok(Self(s.to_owned()))
        } else {
            Err(IdError::Bioguide(s.to_owned()))
        }
    }
}

impl Serialize for BioguideId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl AsRef<str> for BioguideId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(try_from = "u16")]
pub struct Congress(u16);

impl fmt::Display for Congress {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl Serialize for Congress {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.0)
    }
}

impl TryFrom<u16> for Congress {
    type Error = IdError;

    fn try_from(n: u16) -> Result<Self, Self::Error> {
        Self::new(n).ok_or(IdError::Congress(n))
    }
}

impl Congress {
    pub fn new(n: u16) -> Option<Self> {
        (n >= 1).then_some(Self(n))
    }

    pub fn get(self) -> u16 {
        self.0
    }

    pub fn for_date(date: Date) -> Self {
        // A Congress starts January 3 of each odd year. Only correct from 1935
        // on: before the 20th Amendment, Congresses began March 4. Dates before
        // the first Congress (1789) clamp to 1.
        let year = i32::from(date.year());
        let start_year = if year % 2 == 0 {
            year - 1
        } else if date.month() == 1 && date.day() < 3 {
            year - 2
        } else {
            year
        };
        let n = ((start_year - 1789) / 2 + 1).max(1);
        Self(u16::try_from(n).unwrap_or(u16::MAX))
    }

    pub fn current(today: Date) -> Self {
        Self::for_date(today)
    }

    pub fn session_for(date: Date) -> u8 {
        // Sessions start January 3 by default: odd years hold the 1st
        // session, even years the 2nd. Congress can move the start by law,
        // and special sessions aren't counted.
        let started_this_year = date.month() > 1 || date.day() >= 3;
        let odd_year = date.year() % 2 != 0;
        if odd_year == started_this_year { 1 } else { 2 }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "UPPERCASE")]
pub enum BillType {
    Hr,
    Hjres,
    Hconres,
    Hres,
    S,
    Sjres,
    Sconres,
    Sres,
}

impl fmt::Display for BillType {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Hr => "H.R.",
            Self::Hjres => "H.J.Res.",
            Self::Hconres => "H.Con.Res.",
            Self::Hres => "H.Res.",
            Self::S => "S.",
            Self::Sjres => "S.J.Res.",
            Self::Sconres => "S.Con.Res.",
            Self::Sres => "S.Res.",
        })
    }
}

impl BillType {
    pub const ALL: [Self; 8] = [
        Self::Hr,
        Self::Hjres,
        Self::Hconres,
        Self::Hres,
        Self::S,
        Self::Sjres,
        Self::Sconres,
        Self::Sres,
    ];

    pub fn as_path(self) -> &'static str {
        match self {
            Self::Hr => "hr",
            Self::Hjres => "hjres",
            Self::Hconres => "hconres",
            Self::Hres => "hres",
            Self::S => "s",
            Self::Sjres => "sjres",
            Self::Sconres => "sconres",
            Self::Sres => "sres",
        }
    }
}

impl FromStr for BillType {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|t| t.as_path().eq_ignore_ascii_case(s))
            .ok_or_else(|| IdError::BillType(s.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BillId {
    pub congress: Congress,
    pub kind: BillType,
    pub number: u32,
}

impl fmt::Display for BillId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{}-{}-{}",
            self.congress,
            self.kind.as_path(),
            self.number
        )
    }
}

impl FromStr for BillId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parse = || {
            let (congress, rest) = s.split_once('-')?;
            let (kind, number) = rest.split_once('-')?;
            Some(Self {
                congress: Congress::new(congress.parse().ok()?)?,
                kind: kind.parse().ok()?,
                number: number.parse().ok()?,
            })
        };
        parse().ok_or_else(|| IdError::BillId(s.to_owned()))
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
pub enum Chamber {
    House,
    Senate,
}

impl Chamber {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::House => "House of Representatives",
            Self::Senate => "Senate",
        }
    }
}

impl FromStr for Chamber {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "House of Representatives" => Ok(Self::House),
            "Senate" => Ok(Self::Senate),
            _ => Err(IdError::Chamber(s.to_owned())),
        }
    }
}

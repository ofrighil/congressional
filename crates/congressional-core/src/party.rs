use std::convert::Infallible;
use std::str::FromStr;

use serde::{Serialize, Serializer};

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Party {
    Democratic,
    Republican,
    Independent,
    Other(String),
}

impl Party {
    pub fn as_str(&self) -> &str {
        match self {
            Self::Democratic => "Democratic",
            Self::Republican => "Republican",
            Self::Independent => "Independent",
            Self::Other(name) => name,
        }
    }
}

impl Serialize for Party {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl FromStr for Party {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "Democratic" => Self::Democratic,
            "Republican" => Self::Republican,
            "Independent" => Self::Independent,
            other => Self::Other(other.to_owned()),
        })
    }
}

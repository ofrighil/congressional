use std::str::FromStr;

use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
#[error("unknown state {0:?}")]
pub struct StateError(String);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum HouseSeat {
    Voting,
    Delegate,
    ResidentCommissioner,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum State {
    Alabama,
    Alaska,
    AmericanSamoa,
    Arizona,
    Arkansas,
    California,
    Colorado,
    Connecticut,
    Delaware,
    DistrictOfColumbia,
    Florida,
    Georgia,
    Guam,
    Hawaii,
    Idaho,
    Illinois,
    Indiana,
    Iowa,
    Kansas,
    Kentucky,
    Louisiana,
    Maine,
    Maryland,
    Massachusetts,
    Michigan,
    Minnesota,
    Mississippi,
    Missouri,
    Montana,
    Nebraska,
    Nevada,
    NewHampshire,
    NewJersey,
    NewMexico,
    NewYork,
    NorthCarolina,
    NorthDakota,
    NorthernMarianaIslands,
    Ohio,
    Oklahoma,
    Oregon,
    Pennsylvania,
    PuertoRico,
    RhodeIsland,
    SouthCarolina,
    SouthDakota,
    Tennessee,
    Texas,
    Utah,
    Vermont,
    VirginIslands,
    Virginia,
    Washington,
    WestVirginia,
    Wisconsin,
    Wyoming,
}

impl State {
    pub const ALL: [Self; 56] = [
        Self::Alabama,
        Self::Alaska,
        Self::AmericanSamoa,
        Self::Arizona,
        Self::Arkansas,
        Self::California,
        Self::Colorado,
        Self::Connecticut,
        Self::Delaware,
        Self::DistrictOfColumbia,
        Self::Florida,
        Self::Georgia,
        Self::Guam,
        Self::Hawaii,
        Self::Idaho,
        Self::Illinois,
        Self::Indiana,
        Self::Iowa,
        Self::Kansas,
        Self::Kentucky,
        Self::Louisiana,
        Self::Maine,
        Self::Maryland,
        Self::Massachusetts,
        Self::Michigan,
        Self::Minnesota,
        Self::Mississippi,
        Self::Missouri,
        Self::Montana,
        Self::Nebraska,
        Self::Nevada,
        Self::NewHampshire,
        Self::NewJersey,
        Self::NewMexico,
        Self::NewYork,
        Self::NorthCarolina,
        Self::NorthDakota,
        Self::NorthernMarianaIslands,
        Self::Ohio,
        Self::Oklahoma,
        Self::Oregon,
        Self::Pennsylvania,
        Self::PuertoRico,
        Self::RhodeIsland,
        Self::SouthCarolina,
        Self::SouthDakota,
        Self::Tennessee,
        Self::Texas,
        Self::Utah,
        Self::Vermont,
        Self::VirginIslands,
        Self::Virginia,
        Self::Washington,
        Self::WestVirginia,
        Self::Wisconsin,
        Self::Wyoming,
    ];

    pub fn house_seat(self) -> HouseSeat {
        match self {
            Self::AmericanSamoa
            | Self::DistrictOfColumbia
            | Self::Guam
            | Self::NorthernMarianaIslands
            | Self::VirginIslands => HouseSeat::Delegate,
            Self::PuertoRico => HouseSeat::ResidentCommissioner,
            _ => HouseSeat::Voting,
        }
    }

    pub fn code(self) -> &'static str {
        self.info().0
    }

    pub fn name(self) -> &'static str {
        self.info().1
    }

    fn info(self) -> (&'static str, &'static str) {
        match self {
            Self::Alabama => ("AL", "Alabama"),
            Self::Alaska => ("AK", "Alaska"),
            Self::AmericanSamoa => ("AS", "American Samoa"),
            Self::Arizona => ("AZ", "Arizona"),
            Self::Arkansas => ("AR", "Arkansas"),
            Self::California => ("CA", "California"),
            Self::Colorado => ("CO", "Colorado"),
            Self::Connecticut => ("CT", "Connecticut"),
            Self::Delaware => ("DE", "Delaware"),
            Self::DistrictOfColumbia => ("DC", "District of Columbia"),
            Self::Florida => ("FL", "Florida"),
            Self::Georgia => ("GA", "Georgia"),
            Self::Guam => ("GU", "Guam"),
            Self::Hawaii => ("HI", "Hawaii"),
            Self::Idaho => ("ID", "Idaho"),
            Self::Illinois => ("IL", "Illinois"),
            Self::Indiana => ("IN", "Indiana"),
            Self::Iowa => ("IA", "Iowa"),
            Self::Kansas => ("KS", "Kansas"),
            Self::Kentucky => ("KY", "Kentucky"),
            Self::Louisiana => ("LA", "Louisiana"),
            Self::Maine => ("ME", "Maine"),
            Self::Maryland => ("MD", "Maryland"),
            Self::Massachusetts => ("MA", "Massachusetts"),
            Self::Michigan => ("MI", "Michigan"),
            Self::Minnesota => ("MN", "Minnesota"),
            Self::Mississippi => ("MS", "Mississippi"),
            Self::Missouri => ("MO", "Missouri"),
            Self::Montana => ("MT", "Montana"),
            Self::Nebraska => ("NE", "Nebraska"),
            Self::Nevada => ("NV", "Nevada"),
            Self::NewHampshire => ("NH", "New Hampshire"),
            Self::NewJersey => ("NJ", "New Jersey"),
            Self::NewMexico => ("NM", "New Mexico"),
            Self::NewYork => ("NY", "New York"),
            Self::NorthCarolina => ("NC", "North Carolina"),
            Self::NorthDakota => ("ND", "North Dakota"),
            Self::NorthernMarianaIslands => ("MP", "Northern Mariana Islands"),
            Self::Ohio => ("OH", "Ohio"),
            Self::Oklahoma => ("OK", "Oklahoma"),
            Self::Oregon => ("OR", "Oregon"),
            Self::Pennsylvania => ("PA", "Pennsylvania"),
            Self::PuertoRico => ("PR", "Puerto Rico"),
            Self::RhodeIsland => ("RI", "Rhode Island"),
            Self::SouthCarolina => ("SC", "South Carolina"),
            Self::SouthDakota => ("SD", "South Dakota"),
            Self::Tennessee => ("TN", "Tennessee"),
            Self::Texas => ("TX", "Texas"),
            Self::Utah => ("UT", "Utah"),
            Self::Vermont => ("VT", "Vermont"),
            Self::VirginIslands => ("VI", "Virgin Islands"),
            Self::Virginia => ("VA", "Virginia"),
            Self::Washington => ("WA", "Washington"),
            Self::WestVirginia => ("WV", "West Virginia"),
            Self::Wisconsin => ("WI", "Wisconsin"),
            Self::Wyoming => ("WY", "Wyoming"),
        }
    }
}

impl Serialize for State {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.code())
    }
}

impl FromStr for State {
    type Err = StateError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|state| state.code() == s || state.name() == s)
            .ok_or_else(|| StateError(s.to_owned()))
    }
}

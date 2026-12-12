import datetime
import enum
import json
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any


# Values as the Rust side serializes them.
class Chamber(enum.StrEnum):
    HOUSE = "House"
    SENATE = "Senate"


# Parties other than these three (all historical so far) are OTHER;
# Member.party_name keeps the API's name.
class Party(enum.StrEnum):
    DEMOCRATIC = "Democratic"
    REPUBLICAN = "Republican"
    INDEPENDENT = "Independent"
    OTHER = "Other"


@dataclass(frozen=True, slots=True)
class Snapshot[T]:
    value: T
    as_of: datetime.datetime


@dataclass(frozen=True, slots=True)
class Term:
    chamber: Chamber
    congress: int | None
    start_year: int
    end_year: int | None


@dataclass(frozen=True, slots=True)
class Office:
    address: str
    phone: str


@dataclass(frozen=True, slots=True)
class MemberDetails:
    honorific: str | None
    party_code: str
    member_type: str
    birth_year: int | None
    official_url: str | None
    office: Office | None
    sponsored_count: int | None
    cosponsored_count: int | None


@dataclass(frozen=True, slots=True)
class Member:
    id: str
    name: str
    name_inverted: str
    party: Party
    party_name: str
    state: str
    district: int | None
    chamber: Chamber
    image_url: str | None
    terms: tuple[Term, ...]
    is_current: bool
    details: MemberDetails | None


@dataclass(frozen=True, slots=True)
class LatestAction:
    date: datetime.date
    text: str


@dataclass(frozen=True, slots=True)
class Bill:
    id: str
    title: str | None
    introduced: datetime.date
    policy_area: str | None
    latest_action: LatestAction | None


def snapshot[T](raw: str, convert: Callable[[Any], T]) -> Snapshot[T]:
    data = json.loads(raw)
    return Snapshot(
        value=convert(data["value"]),
        as_of=datetime.datetime.fromisoformat(data["as_of"]),
    )


def members(data: list[dict[str, Any]]) -> list[Member]:
    return [member(m) for m in data]


def member(data: dict[str, Any]) -> Member:
    details = data["details"]
    return Member(
        id=data["id"],
        name=data["name"],
        name_inverted=data["name_inverted"],
        party=_party(data["party"]),
        party_name=data["party"],
        state=data["state"],
        district=data["district"],
        chamber=Chamber(data["chamber"]),
        image_url=data["image_url"],
        terms=tuple(_term(t) for t in data["terms"]),
        is_current=data["is_current"],
        details=None if details is None else _details(details),
    )


def _party(name: str) -> Party:
    try:
        return Party(name)
    except ValueError:
        return Party.OTHER


def _term(data: dict[str, Any]) -> Term:
    return Term(
        chamber=Chamber(data["chamber"]),
        congress=data["congress"],
        start_year=data["start_year"],
        end_year=data["end_year"],
    )


def _details(data: dict[str, Any]) -> MemberDetails:
    office = data["office"]
    return MemberDetails(
        honorific=data["honorific"],
        party_code=data["party_code"],
        member_type=data["member_type"],
        birth_year=data["birth_year"],
        official_url=data["official_url"],
        office=None if office is None else Office(**office),
        sponsored_count=data["sponsored_count"],
        cosponsored_count=data["cosponsored_count"],
    )


def bills(data: list[dict[str, Any]]) -> list[Bill]:
    return [_bill(b) for b in data]


def _bill(data: dict[str, Any]) -> Bill:
    action = data["latest_action"]
    return Bill(
        id=data["id"],
        title=data["title"],
        introduced=datetime.date.fromisoformat(data["introduced"]),
        policy_area=data["policy_area"],
        latest_action=None
        if action is None
        else LatestAction(
            date=datetime.date.fromisoformat(action["date"]), text=action["text"]
        ),
    )

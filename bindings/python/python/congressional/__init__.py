import json
import os
from typing import Any

from . import _congressional, _types
from ._congressional import ApiError, CongressionalError, NetworkError, NotCachedError
from ._types import (
    Bill,
    Chamber,
    LatestAction,
    Member,
    MemberDetails,
    Office,
    Party,
    Snapshot,
    Term,
)

__all__ = [
    "ApiError",
    "Bill",
    "Chamber",
    "Client",
    "CongressionalError",
    "LatestAction",
    "Member",
    "MemberDetails",
    "NetworkError",
    "NotCachedError",
    "Office",
    "Party",
    "Snapshot",
    "Term",
]


class Client:
    """A congress.gov client that answers from a local SQLite cache.

    The API key comes from ``api_key``, else ``CONGRESS_API_KEY``. With
    ``offline=True`` the key is never read and nothing goes over the network.
    The cache defaults to ``$CONGRESSIONAL_DATA_DIR/congressional.db``, else
    ``$XDG_DATA_HOME/congressional/congressional.db``, else
    ``~/.local/share/congressional/congressional.db``, the same file the
    ``congressional`` command uses.

    Calls on one object run one at a time; other threads keep running.
    """

    __slots__ = ("_inner",)

    def __init__(
        self,
        db: str | os.PathLike[str] | None = None,
        *,
        offline: bool = False,
        api_key: str | None = None,
    ) -> None:
        self._inner = _congressional.Client(db, offline=offline, api_key=api_key)

    def __repr__(self) -> str:
        return f"Client(db={str(self._inner.db)!r}, offline={self._inner.offline})"

    def refresh_members(self) -> int:
        """Fetch the current member list into the cache; returns how many."""
        return self._inner.refresh_members()

    def refresh_member(self, id: str) -> None:
        """Fetch one member's details and sponsored bills into the cache."""
        self._inner.refresh_member(id)

    def members(self, chamber: Chamber | None = None) -> Snapshot[list[Member]]:
        """Current members, by state, district, and name; senators first."""
        value = None if chamber is None else Chamber(chamber).value
        return _types.snapshot(self._inner.members(value), _types.members)

    def search(self, name: str) -> Snapshot[list[Member]]:
        """Members whose name has every word of ``name``, current or former."""
        return _types.snapshot(self._inner.search(name), _types.members)

    def member(self, id: str) -> Snapshot[Member]:
        return _types.snapshot(self._inner.member(id), _types.member)

    def recent_sponsored(self, id: str) -> Snapshot[list[Bill]]:
        """The member's newest sponsored bills (one page), newest first."""
        return _types.snapshot(self._inner.recent_sponsored(id), _types.bills)

    def report(self, id: str) -> bytes:
        """The member's PDF report."""
        return self._inner.report(id)

    def report_data(self, id: str) -> dict[str, Any]:
        """The data behind the member's PDF report."""
        return json.loads(self._inner.report_data(id))

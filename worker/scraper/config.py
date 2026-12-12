"""Worker configuration, read from environment variables only.

Every name used here must also be listed in `.env.example` and in
docs/configuration.md (checked by scripts/check-env-example.sh).
Error messages carry variable names only, never values.
"""
from __future__ import annotations

import os
from dataclasses import dataclass, field
from typing import Callable, Mapping, Optional

REQUIRED = (
    "DATABASE_URL",
    "REDDIT_CLIENT_ID",
    "REDDIT_CLIENT_SECRET",
    "REDDIT_USER_AGENT",
)

EXIT_CONFIG = 78  # EX_CONFIG, same as the Rust service


class ConfigError(Exception):
    """Plain-language message naming the variables, never their values."""

    def __init__(self, missing: list[str]):
        self.missing = missing
        super().__init__(
            "missing required configuration: "
            + ", ".join(missing)
            + ". Set them in the environment (see .env.example)."
        )


@dataclass(frozen=True)
class Config:
    database_url: str = field(repr=False)
    reddit_client_id: str = field(repr=False)
    reddit_client_secret: str = field(repr=False)
    reddit_user_agent: str = field(repr=False)

    def __repr__(self) -> str:  # holds secrets: never show values
        return "Config(<redacted>)"

    __str__ = __repr__


def load(environ: Optional[Mapping[str, str]] = None) -> Config:
    """Read the configuration. Blank or whitespace-only counts as missing."""
    env = os.environ if environ is None else environ
    get: Callable[[str], str] = lambda k: (env.get(k) or "").strip()
    missing = [k for k in REQUIRED if not get(k)]
    if missing:
        raise ConfigError(missing)
    return Config(
        database_url=get("DATABASE_URL"),
        reddit_client_id=get("REDDIT_CLIENT_ID"),
        reddit_client_secret=get("REDDIT_CLIENT_SECRET"),
        reddit_user_agent=get("REDDIT_USER_AGENT"),
    )

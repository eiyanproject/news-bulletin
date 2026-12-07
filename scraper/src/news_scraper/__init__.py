"""News Bulletin scraper worker (skeleton)."""

__version__ = "0.1.0"


def build_info() -> dict[str, str]:
    """Version info, mirrors the server's build_info metric."""
    return {"name": "news-scraper", "version": __version__}

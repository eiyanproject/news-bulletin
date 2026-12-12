"""Entry point. Refuses to start, with a plain message, if configuration is missing."""
import sys

from .config import EXIT_CONFIG, ConfigError, load


def main() -> int:
    try:
        load()
    except ConfigError as e:
        print(f"news-bulletin worker: {e}", file=sys.stderr)
        return EXIT_CONFIG
    print("news-bulletin worker: configuration ok (job loop not built yet)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

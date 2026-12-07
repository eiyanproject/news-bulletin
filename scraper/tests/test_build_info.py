from news_scraper import __version__, build_info


def test_build_info_reports_version():
    assert build_info() == {"name": "news-scraper", "version": __version__}

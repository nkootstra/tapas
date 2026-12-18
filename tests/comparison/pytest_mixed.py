import warnings

import pytest


def test_warning():
    warnings.warn("legacy option is deprecated")


@pytest.mark.skip(reason="offline fixture")
def test_skipped():
    pass

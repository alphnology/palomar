"""Function-scoped owned fixtures; attach-only instances are created explicitly by users."""
import os
from uuid import uuid4
import pytest
from . import Server


def pytest_addoption(parser):
    group = parser.getgroup("palomar")
    group.addoption("--palomar-binary", help="Explicit Palomar binary for isolated test instances")
    group.addoption("--palomar-startup-timeout", type=float, default=10)


@pytest.fixture
def palomar_token():
    return str(uuid4())


@pytest.fixture
def palomar_app_secret():
    return str(uuid4())


@pytest.fixture
def palomar_server(request, palomar_token, palomar_app_secret):
    binary = request.config.getoption("--palomar-binary") or os.environ.get("PALOMAR_TEST_BINARY")
    if not binary:
        raise pytest.UsageError("Set --palomar-binary or PALOMAR_TEST_BINARY to an explicit test binary")
    with Server(binary, startup_timeout=request.config.getoption("--palomar-startup-timeout"),
                token=palomar_token, app_secret=palomar_app_secret) as server:
        yield server


@pytest.fixture
def palomar(palomar_server):
    return palomar_server.client

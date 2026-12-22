"""Component contract tests using LNbits' Wasmtime host and isolated SQLite tables."""

import asyncio
import base64
import io
import json
import os
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch
from uuid import uuid4

import pytest
from PIL import Image

ROOT = Path(os.environ.get("GERTYBOX_ROOT", Path(__file__).resolve().parents[1]))
PROFILES = {
    "epaper_960x540": (960, 540, "L"),
    "epaper_800x480": (800, 480, "L"),
    "colour_480x320": (480, 320, "RGB"),
    "colour_480x272": (480, 272, "RGB"),
    "colour_240x240": (240, 240, "RGB"),
}
SETTINGS = {
    "name": "Office",
    "profile": "epaper_960x540",
    "origin": "https://display.example",
    "screens": ["fun_satoshi_quotes", "fun_exchange_market_rate"],
    "currency": "USD",
    "refresh_seconds": 300,
}


@pytest.fixture
def anyio_backend():
    return "asyncio"


@pytest.fixture
async def host(tmp_path, monkeypatch):
    monkeypatch.setenv("LNBITS_DATA_FOLDER", str(tmp_path))
    monkeypatch.setenv("LNBITS_DATABASE_URL", "")
    monkeypatch.setenv("LNBITS_BACKEND_WALLET_CLASS", "FakeWallet")
    import lnbits.db as db
    from lnbits.core.wasm_ext.api.host import ExtensionHostAPI
    from lnbits.core.wasm_ext.api.permissions import validate_wasm_extension_permissions
    from lnbits.core.wasm_ext.api.runtime import ExtensionAPIHost
    from lnbits.core.wasm_ext.storage.crud import (
        _run_storage_migration,
        storage_get_row_owner_id,
    )
    from lnbits.core.wasm_ext.wasm.invoke import _invoke_wasm_extension_export_sync
    from lnbits.core.wasm_ext.wasm.loader import load_wasm_extension
    from lnbits.settings import settings

    monkeypatch.setattr(db, "DB_TYPE", db.SQLITE)
    monkeypatch.setattr(settings, "lnbits_database_url", None)
    monkeypatch.setattr(settings, "lnbits_data_folder", str(tmp_path))
    extensions = tmp_path / "extensions"
    extensions.mkdir()
    (extensions / "gertybox").symlink_to(ROOT, target_is_directory=True)
    monkeypatch.setattr(settings, "lnbits_wasm_extensions_path", str(extensions))
    async with db.Database("ext_gertybox").connect() as conn:
        for path in sorted((ROOT / "storage/migrations").glob("*.json")):
            await _run_storage_migration(conn, path)
    ext = load_wasm_extension("gertybox", ROOT)
    info = SimpleNamespace(id="gertybox", is_admin_only=False)
    validate_wasm_extension_permissions(info, ext.config.permissions, ext.config)
    limits = {
        k: v for k, v in settings.model_dump().items() if k.startswith("wasm_runtime_")
    }
    state = SimpleNamespace(now=1782000000, jobs={}, balance=42000)
    native = ExtensionAPIHost.invoke

    async def invoke(self, name, data=None):
        request = self._request_model(self._require_method(name), data)
        if name == "system.now":
            return {"timestamp": state.now}
        if name == "utils.currencies.rate":
            return {"price": 90561.74}
        if name.startswith(("wallet.", "scheduler.")):
            assert self.api.context in ("user", "schedule")
            assert self.api.user_id
        if name == "wallet.list_user_wallets":
            assert request.wallet_type == "lightning"
            return {"wallets": [{"id": self.api.user_id, "name": "Private wallet"}]}
        if name == "wallet.balance":
            assert request.wallet_id == self.api.user_id
            return {"balanceMsat": state.balance}
        if name == "wallet.list_payments":
            assert request.wallet_id == self.api.user_id
            return {
                "items": [
                    {
                        "amountMsat": -2990,
                        "feeMsat": 10,
                        "status": "success",
                        "timestamp": state.now - 200,
                    }
                ],
                "nextCursor": None,
            }
        if name == "scheduler.set":
            assert request.scope == "user" and request.cron_expression == "*/5 * * * *"
            state.jobs[request.id] = json.loads(request.payload_json)
            return {"scheduleJson": "{}"}
        if name == "scheduler.delete":
            return {"deleted": state.jobs.pop(request.id, None) is not None}
        return await native(self, name, data)

    async def call(export, data=None, user="alice"):
        data = data or {}
        context, owner = "user", None
        if export in ("device-page", "device-image"):
            context, user = "event", None
            owner = await storage_get_row_owner_id("gertybox", "devices", data["id"])
        elif export == "refresh-wallet":
            context = "schedule"
        api = ExtensionHostAPI(
            "gertybox",
            ext.config.permissions,
            context=context,
            user_id=user,
            owner_id=owner,
        )
        with patch.object(ExtensionAPIHost, "invoke", invoke):
            return await asyncio.to_thread(
                _invoke_wasm_extension_export_sync,
                ext,
                export,
                data,
                api,
                asyncio.get_running_loop(),
                uuid4().hex,
                limits,
            )

    state.call = call
    return state


@pytest.mark.anyio
async def test_device_contract(host):
    from lnbits.core.wasm_ext.routes.download import _download_response, _MAX_BYTES
    from lnbits.core.wasm_ext.routes.response import wasm_http_response

    call = host.call
    for profile, (width, height, mode) in PROFILES.items():
        settings = {**SETTINGS, "profile": profile}
        device = (await call("save-device", {"settings": settings}))["body"]
        identifier = device["id"]
        auth = {"id": identifier, "token": device["url"].split("/")[-1]}
        assert (await call("device-page", {"id": identifier}))["status"] == 404
        assert (await call("device-page", {**auth, "token": "wrong"}))["status"] == 404
        assert (await call("list-devices", user="bob"))["body"]["devices"] == []
        assert (await call("preview", auth, "bob"))["status"] == 404
        assert (await call("delete-device", auth, "bob"))["status"] == 404
        response = await call("device-page", auth)
        assert (
            wasm_http_response(response).headers["cache-control"] == "private, no-store"
        )
        page = response["body"]
        assert "Office" not in str(page) and auth["token"] not in str(page)
        assert page["page"] == 0 and page["next_page"] == 1
        assert page["width"] == width and page["height"] == height
        assert (await call("device-page", {**auth, "page": "9"}))["body"] == page
        revision = page["image_revision"]
        assert (
            page["image_url"]
            == f"https://display.example/api/v1/ext/gertybox/images/{identifier}/{revision}.png"
        )
        request = {"id": identifier, "revision": revision}
        image = _download_response(await call("device-image", request), _MAX_BYTES)
        assert (
            image.headers["content-disposition"]
            == 'attachment; filename="gertybox.png"'
        )
        assert image.headers["content-type"] == "image/png"
        preview = await call("preview", {"id": identifier})
        assert base64.b64decode(preview["body"]["png"]) == image.body
        with Image.open(io.BytesIO(image.body)) as png:
            assert png.mode == mode and png.size == (width, height)
            assert len(png.getcolors()) >= 2
        second = (await call("device-page", {**auth, "page": "1"}))["body"]
        assert second["next_page"] == 0
        assert (
            await call(
                "device-image", {"id": identifier, "revision": second["image_revision"]}
            )
        )["status"] == 200
        await call(
            "save-device", {"id": identifier, "settings": settings, "rotate": True}
        )
        assert (await call("device-page", auth))["status"] == 404
        assert (await call("device-image", request))["status"] == 410
        await call("delete-device", {"id": identifier})
        assert (await call("list-devices"))["body"]["devices"] == []


@pytest.mark.anyio
async def test_history_is_refreshed_only_as_owner(host):
    call = host.call
    settings = {**SETTINGS, "screens": ["wallet_history"], "wallet_id": "alice"}
    assert (await call("save-device", {"settings": settings}, "bob"))["status"] == 422
    initial = (await call("save-device", {"settings": SETTINGS}))["body"]
    device = (await call("save-device", {"id": initial["id"], "settings": settings}))[
        "body"
    ]
    assert device["url"] != initial["url"]
    auth = {"id": device["id"], "token": device["url"].split("/")[-1]}
    page = (await call("device-page", auth))["body"]
    assert "alice" not in str(page) and "42000" not in str(page)
    first = {"id": device["id"], "revision": page["image_revision"]}
    assert (await call("device-image", first))["status"] == 200
    host.now += 901
    assert (await call("device-page", auth))["status"] == 503
    assert (await call("device-image", first))["status"] == 410
    (job,) = host.jobs
    host.balance = 86000
    payload = {"scheduleId": job, "data": host.jobs[job]}
    assert (await call("refresh-wallet", payload))["ok"]
    assert (await call("device-page", auth))["status"] == 200
    await call("delete-device", {"id": device["id"]})
    assert not host.jobs

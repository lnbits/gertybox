# Gertybox

Gertybox is a Rust WebAssembly port of [Gerty](https://github.com/lnbits/gerty) for LNbits 1.8.0-rc1 or later. This development release supports Satoshi quotes, Bitcoin prices, and a 30-day Lightning wallet balance chart. It creates new displays in separate storage. Existing Gerty devices, keys and settings are left untouched.

## Pair a display

1. Install the **gertybox.zip** release asset from the WASM development registry and approve its permissions. The GitHub source archive includes development helpers and cannot be installed directly.
2. Open **Gertybox** at `/ext/gertybox` on the HTTPS address reachable by your display. The saved URL uses this origin.
3. Choose a name, screen size, refresh interval and screens. Save the display and check the preview.
4. Open **Show private device URL** and copy the link into the display's page URL setting. Update any firmware that hardcodes the original Gerty route.

The URL grants read access to all enabled screens, including wallet balances. Keep it out of logs, screenshots and public channels. **Replace URL** disconnects previous clients. Changing the selected wallet also replaces the URL. Deleting the display invalidates its links.

## Device protocol

Request `GET /api/v1/ext/gertybox/pages/{id}/{token}`. Append `/{page}` for the next zero-based screen. Out-of-range requests return the first screen. The schema version 1 response includes an absolute `image_url`, `image_revision`, `refresh_seconds`, `page`, `page_count`, `next_page`, `screen_name`, `device_type`, dimensions and colour theme.

Download the PNG at `image_url`, wait for `refresh_seconds`, then request `next_page`. LNbits serves PNG bytes as an attachment. The extension keeps one snapshot per screen for at most 24 hours. HTTP 410 means the image expired or was replaced. Fetch the page again. On a temporary data error, keep the last displayed image and retry.

E-paper uses 8-bit grayscale at 960 × 540 or 800 × 480. Colour uses RGB at 480 × 320, 480 × 272 or 240 × 240 with the Orange Pill palette. Timestamps use UTC.

## Permissions and limits

- Private extension storage holds settings, pairing tokens and screen snapshots. Downloads serve the images. LNbits currency utilities supply prices.
- Select an owned Lightning wallet to enable its chart. The extension uses wallet listing, balance and payment read access. No invoice keys, payment credentials or spending grants are required.
- The owner refreshes the chart on save. One user schedule per wallet-enabled display updates the daily closes every five minutes. Leave the LNbits scheduler enabled. The public route only reads the cached chart. After 15 minutes without a successful update it stops serving that chart.
- Calculations include outgoing fees and pending debits. Up to 1,600 payments in the last 30 UTC days fit the per-refresh budget. Larger histories are rejected to avoid showing a partial chart. The manifest requests up to ten scheduled displays per user.
- The initial port does not yet include Gerty's other dashboards, photo gallery, sleep schedules, additional themes or automatic data import. Physical firmware compatibility still needs verification.

## Development

Use stable Rust with the `wasm32-wasip2` target, Node.js and the LNbits Python environment. Run these commands from the extension directory.

```sh
make check
make build
make package
PYTHONPATH=/path/to/lnbits make check-host PYTHON=/path/to/lnbits/.venv/bin/python
```

The runtime ZIP is written to `dist/gertybox.zip`. Build before committing so `wasm/module.wasm` matches the source. The component tests run with LNbits' Wasmtime host and isolated SQLite storage. They simulate rates, wallet reads and scheduling.

The five direct Rust dependencies provide WIT bindings, typed data, JSON, PNG encoding and base64 transport. The original Gerty icon, quotes and Pixel Operator typeface come from [Gerty at 7bddb4b](https://github.com/lnbits/gerty/tree/7bddb4bd13d0aa7f0d1cf31e758c576260d32b29). The MIT license and the font's CC0 notice are included. To rebuild the bundled glyph table run `python dev/font.py` with LNbits' Pillow installation.

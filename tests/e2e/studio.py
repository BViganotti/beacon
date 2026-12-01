#!/usr/bin/env python3
"""Playwright end-to-end check for the Beacon Studio.

Start the release launcher, drive the real browser UI, inject a link cut, and
verify that the mesh repairs, the inspector loads a route table, pause/step
work, and no JavaScript errors are emitted.

Run with: python3 tests/e2e/studio.py
"""

from __future__ import annotations

import os
import select
import subprocess
import sys
import time
from pathlib import Path

from playwright.sync_api import sync_playwright


ROOT = Path(__file__).resolve().parents[2]
BINARY = Path(os.environ.get("BEACON_BIN", ROOT / "target/release/beacon"))
SCREENSHOT = ROOT / "docs" / "screenshot.png"


def start_server() -> tuple[subprocess.Popen[str], str]:
    if not BINARY.exists():
        raise SystemExit(f"missing {BINARY}; run `cargo build --release -p beacon-app` first")
    process = subprocess.Popen(
        [str(BINARY), "--no-open", "--port", "0"],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        bufsize=1,
    )
    assert process.stdout is not None
    deadline = time.time() + 15
    while time.time() < deadline:
        ready, _, _ = select.select([process.stdout], [], [], 0.5)
        if not ready:
            if process.poll() is not None:
                raise SystemExit(f"server exited: {process.stderr.read() if process.stderr else ''}")
            continue
        line = process.stdout.readline()
        if line.startswith("BEACON_URL="):
            return process, line.strip().split("=", 1)[1]
    process.kill()
    raise SystemExit("server did not print a URL within 15 seconds")


def wait_for(predicate, timeout: float, description: str):
    deadline = time.time() + timeout
    while time.time() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.2)
    raise AssertionError(f"timed out waiting for {description}")


def parse_int(text: str | None) -> int:
    if not text:
        return 0
    digits = "".join(character for character in text if character.isdigit())
    return int(digits) if digits else 0


def parse_tick(text: str | None) -> int:
    if not text:
        return 0
    after = text.split("tick", 1)[-1]
    number = after.strip().split(" ", 1)[0].replace(",", "")
    return int(number) if number.isdigit() else 0


def main() -> int:
    process, url = start_server()
    errors: list[str] = []
    try:
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(headless=True)
            page = browser.new_page(viewport={"width": 1500, "height": 1180})
            page.on("pageerror", lambda error: errors.append(f"pageerror: {error}"))
            page.on(
                "console",
                lambda message: errors.append(f"console {message.type}: {message.text}")
                if message.type == "error"
                else None,
            )
            page.goto(url, wait_until="domcontentloaded")
            page.wait_for_selector("#map", timeout=10_000)

            wait_for(
                lambda: page.locator("#metric-delivered").text_content() not in (None, "0", "—"),
                timeout=25,
                description="a delivered packet",
            )
            assert page.locator("#list-links .list-row").count() > 3, "links list is empty"
            assert page.locator("#list-nodes .list-row").count() == 12, "node list mismatch"
            assert page.locator("#trace-list li").count() > 0, "trace list is empty"
            assert page.locator("#metric-scenario").text_content() == "crossroads"

            # Switch scenarios through the UI and back. Loading resets the tick.
            page.select_option("#scenario-select", "partition-repair")
            page.click("#btn-load")
            wait_for(
                lambda: page.locator("#metric-scenario").text_content() == "partition-repair",
                timeout=8,
                description="partition-repair scenario load",
            )
            wait_for(
                lambda: page.locator("#list-nodes .list-row").count() == 6,
                timeout=5,
                description="partition-repair node list",
            )
            page.click("#btn-pause")
            time.sleep(0.3)
            page.select_option("#scenario-select", "crossroads")
            page.click("#btn-load")
            wait_for(
                lambda: page.locator("#metric-scenario").text_content() == "crossroads",
                timeout=8,
                description="crossroads scenario reload",
            )
            wait_for(
                lambda: page.locator("#list-nodes .list-row").count() == 12,
                timeout=5,
                description="crossroads node list",
            )
            page.click("#btn-pause")

            # Pause and verify the tick freezes.
            time.sleep(0.6)
            assert "paused" in (page.locator("#run-status").text_content() or "").lower()
            paused_tick = parse_tick(page.locator("#tick-label").text_content())
            time.sleep(0.7)
            frozen_tick = parse_tick(page.locator("#tick-label").text_content())
            assert paused_tick == frozen_tick, "simulation did not pause"

            # Keyboard shortcut: Space resumes, then pauses again.
            page.keyboard.press("Space")
            time.sleep(0.5)
            assert "running" in (page.locator("#run-status").text_content() or "").lower()
            assert parse_tick(page.locator("#tick-label").text_content()) > frozen_tick
            page.keyboard.press("Space")
            time.sleep(0.3)
            assert "paused" in (page.locator("#run-status").text_content() or "").lower()
            paused_tick = parse_tick(page.locator("#tick-label").text_content())
            assert "paused" in (page.locator("#run-status").text_content() or "").lower()

            # Step exactly one tick.
            page.click("#btn-step")
            time.sleep(0.4)
            stepped_tick = parse_tick(page.locator("#tick-label").text_content())
            assert stepped_tick == paused_tick + 1, f"step did not advance one tick: {paused_tick} -> {stepped_tick}"

            # Cut a real link through the UI, then resume and wait for repair.
            cut_buttons = page.locator('#list-links button[data-action="cut"]')
            assert cut_buttons.count() > 0, "no cuttable links"
            first = cut_buttons.first
            endpoints = (first.get_attribute("data-a"), first.get_attribute("data-b"))
            first.click()
            time.sleep(0.5)
            repairs_before = parse_int(page.locator("#metric-repairs").text_content())
            page.click("#btn-pause")
            wait_for(
                lambda: parse_int(page.locator("#metric-repairs").text_content()) > repairs_before,
                timeout=20,
                description="route repair after link cut",
            )
            trace_text = page.locator("#trace-list").inner_text()
            assert "route" in trace_text.lower() or "repair" in trace_text.lower(), "repair not visible in trace"
            print(f"cut link {endpoints} and repaired")

            # Select a node and confirm the inspector fetches its route table.
            page.click("#tab-nodes")
            page.locator("#list-nodes .list-row").first.click()
            wait_for(
                lambda: page.locator("#inspector .route-table tbody tr").count() > 0,
                timeout=8,
                description="route table rows",
            )
            assert (page.locator("#inspector-kind").text_content() or "").lower() == "node"

            # Take a clean documentation screenshot.
            page.evaluate("document.querySelector('.sidebar').scrollTop = 0")
            time.sleep(3.0)
            page.screenshot(path=str(SCREENSHOT), full_page=False)
            assert not errors, "browser errors: " + "; ".join(errors[:5])

            browser.close()
    finally:
        process.kill()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
    print(f"E2E PASS · screenshot at {SCREENSHOT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { withReaderBrowser } from "./readerBrowser.mjs";

await withReaderBrowser(async ({ call, evaluate, errors, port }) => {
  await call("Page.navigate", {
    url: `http://127.0.0.1:${port}/tests/calendar.browser.html`,
  });
  for (let i = 0; i < 150; i++) {
    await sleep(100);
    if (await evaluate("typeof showCalendar === 'function'")) break;
    if (errors.length || i === 149)
      throw Error(errors.join("\n") || "Calendar failed to mount");
  }
  const frame =
    "new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))";
  for (const [width, theme, locale] of [
    [1080, "paper_light", "id"],
    [390, "obsidian_dark", "en"],
    [320, "warm_sepia", "id"],
  ]) {
    await call("Emulation.setDeviceMetricsOverride", {
      width,
      height: 600,
      deviceScaleFactor: 1,
      mobile: width < 500,
    });
    for (const days of [30, 7, 1, 90, 180, 365, 1095]) {
      await evaluate(
        `showCalendar(${days}, "${theme}", "${locale}"); ${frame}`,
      );
      const result = await evaluate(`(() => {
        const grid = document.querySelector(".hr-calendar");
        const dates = [...grid.querySelectorAll("button")];
        const boxes = dates.map(day => day.getBoundingClientRect());
        const panel = grid.closest("section");
        const rect = panel.getBoundingClientRect();
        return {
          count: dates.length,
          width: grid.scrollWidth - grid.clientWidth,
          left: Math.min(...boxes.map(b => b.left)) - rect.left,
          right: rect.right - Math.max(...boxes.map(b => b.right)),
          rows: new Set(boxes.map(b => b.top)).size,
          height: boxes[0].height,
          label: grid.firstElementChild.innerText,
          selected: dates.findIndex(day => day.matches('[aria-pressed="true"]')),
          overflow: panel.scrollWidth - panel.clientWidth,
        };
      })()`);
      assert.equal(result.count, days);
      assert.equal(result.overflow, 0);
      assert.ok(result.height >= 44);
      assert.equal(result.selected, Math.max(0, days - 2));
      if (days <= 30) {
        assert.equal(result.width, 0);
        assert.ok(result.left < 20 && result.right < 20);
        assert.equal(result.rows, days === 30 ? 5 : 1);
        if (days === 7)
          assert.equal(result.label, locale === "id" ? "Min" : "Sun");
      } else {
        assert.equal(result.rows, 7);
        if (days >= 365) assert.ok(result.width > 0);
        assert.ok(result.right >= 0 && result.right < 20);
      }
      if (days === 30) {
        assert.equal(result.label, locale === "id" ? "Sen" : "Mon");
        const first = 'document.querySelector(".hr-calendar button")';
        assert.equal(
          await evaluate(
            `${first}.offsetLeft === document.querySelector(".hr-calendar-weekday:nth-child(5)").offsetLeft`,
          ),
          true,
        );
        await evaluate(`${first}.click(); ${frame}`);
        assert.equal(
          await evaluate(
            'document.querySelector("[aria-live]").innerText.includes("2026")',
          ),
          true,
        );
        assert.equal(
          await evaluate(
            'document.querySelectorAll("button[aria-pressed=true]").length',
          ),
          1,
        );
      }
    }
    await evaluate(`showCalendar(0, "${theme}", "${locale}"); ${frame}`);
    assert.equal(
      await evaluate('document.querySelector(".hr-calendar") === null'),
      true,
    );
  }
  assert.deepEqual(errors, []);
});

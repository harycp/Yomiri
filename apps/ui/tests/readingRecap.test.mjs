import test from "node:test";
import assert from "node:assert/strict";
import { recentUnfinished } from "../src/lib/continueReading.ts";
import { calendarRange, earnedMilestones } from "../src/lib/readingRecap.ts";
import {
  layoutRecap,
  recapFooter,
  renderQuote,
  templates,
  formats,
} from "../src/lib/quoteCard.ts";

test("calendar recap uses the local day, Monday weeks and leap years", () => {
  assert.deepEqual(calendarRange("2026-01-01", "week", 0), {
    start: "2025-12-29",
    end: "2026-01-01",
    days: 4,
  });
  assert.deepEqual(calendarRange("2024-03-01", "month", -1), {
    start: "2024-02-01",
    end: "2024-02-29",
    days: 29,
  });
  assert.deepEqual(calendarRange("2025-01-06", "week", -1), {
    start: "2024-12-30",
    end: "2025-01-05",
    days: 7,
  });
  assert.deepEqual(calendarRange("2025-02-01", "year", -1), {
    start: "2024-01-01",
    end: "2024-12-31",
    days: 366,
  });
  assert.equal(calendarRange("2024-11-01", "month", 0).days, 1);
});

test("show only achieved stamps and never count listening as reading", () => {
  const before = {
    books_finished: 0,
    longest_streak_days: 2,
    total_seconds: 3599,
    listening_seconds: 7200,
  };
  assert.deepEqual(earnedMilestones(before), []);
  assert.deepEqual(
    earnedMilestones({
      ...before,
      books_finished: 1,
      total_seconds: 3600,
      longest_streak_days: 3,
    }),
    ["finish", "streak", "time"],
  );
});

test("continue reading ranks at most three real resume positions across time zones", () => {
  const books = Array.from("abcdefgh", (id) => ({
    id,
    deleted_at: id === "a" ? "2026" : null,
  }));
  const progress = Object.fromEntries(
    books.map(({ id }, i) => [
      id,
      {
        updated_at: "2026-01-01T0" + (8 - i) + ":00:00Z",
        percentage: 10,
        page: 1,
        chapter_index: 0,
      },
    ]),
  );
  progress.b.cycle = { finished_at: "2026-01-01" };
  progress.c.percentage = 0;
  progress.d.updated_at = "2026-01-01T08:00:00+07:00";
  progress.e.percentage = 100;
  progress.f.percentage = 0;
  progress.f.page = 2;
  assert.deepEqual(
    recentUnfinished(books, progress).map((r) => r.book.id),
    ["e", "f", "g"],
  );
  assert.deepEqual(recentUnfinished(books, {}), []);
});

const measure = (font, line) =>
  Number(font.match(/(\d+)px/)[1]) * Array.from(line).length * 0.55;
const recap = {
  heading: "Weekly recap",
  period: "Dec 21 – Dec 27",
  featured: {
    title: "SECRET <script>",
    coverUrl: "private-url",
    subtitle: "Top book",
  },
  slides: [
    {
      label: "Reading time",
      value: "42 min",
      details: [["Books", "2"]],
      bars: [0, 42, 12],
    },
    { label: "Streak", value: "3", milestone: true, details: [["Days", "3"]] },
  ],
};
test("the full recap carousel is anonymous by default, including SVG and accessibility labels", () => {
  const data = recapFooter(recap, false);
  assert.equal(data.coverUrl, undefined);
  for (const template of templates)
    for (const format of formats) {
      const layout = layoutRecap(format, recap, measure, template);
      assert.equal(layout.slides.length, 2);
      assert.doesNotMatch(JSON.stringify(layout), /SECRET|private-url/);
      recap.slides.forEach((recapSlide, index) => {
        const svg = renderQuote(
          layout,
          {
            data,
            recapSlide,
            palette: "Editorial",
            index,
            stamp: "",
            cover: null,
            showProgress: false,
          },
          measure,
        );
        assert.doesNotMatch(svg, /SECRET|private-url|NaN|undefined|Infinity/);
        assert.match(svg, new RegExp(index + 1 + " / 2"));
        assert.ok(svg.includes(recapSlide.label));
        if (index === 1) assert.match(svg, /<circle/);
      });
    }
});
test("opted-in recap escapes the title and never embeds its source URL", () => {
  const data = recapFooter(recap, true);
  const layout = layoutRecap("9:16", recap, measure, "Editorial");
  const svg = renderQuote(
    layout,
    {
      data,
      recapSlide: recap.slides[0],
      palette: "Sepia",
      index: 0,
      stamp: "",
      cover: null,
      showProgress: false,
    },
    measure,
  );
  assert.match(svg, /SECRET &lt;script&gt;/);
  assert.doesNotMatch(svg, /private-url|<script>/);
  assert.equal(layout.w, 1080);
  assert.equal(layout.h, 1920);
});

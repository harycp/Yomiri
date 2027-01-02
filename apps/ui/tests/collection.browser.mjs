import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { withReaderBrowser } from "./readerBrowser.mjs";
await withReaderBrowser(async ({ call, evaluate, errors, port }) => {
  await call("Page.navigate", {
    url: `http://127.0.0.1:${port}/tests/collection.browser.html`,
  });
  const wait = async (expr) => {
    for (let i = 0; i < 120; i++) {
      await sleep(100);
      if (errors.length) throw Error(errors.join("\n"));
      if (await evaluate(expr)) return;
    }
    throw Error("Timed out: " + expr);
  };
  await wait("typeof show==='function'");
  const run = (expr) =>
    evaluate(
      expr +
        "; new Promise(done => requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))",
    );
  const size = (width) =>
    call("Emulation.setDeviceMetricsOverride", {
      width,
      height: 740,
      deviceScaleFactor: 1,
      mobile: width < 500,
    });
  const count = () =>
    evaluate("document.querySelectorAll('[aria-checked=true]').length");
  const click = (name, dialog = false) =>
    run(
      `button("${name}",${dialog ? "document.querySelector('dialog[open]')" : "document"}).click()`,
    );
  const hit = (i) =>
    evaluate(
      `(()=>{const r=document.querySelectorAll(".hr-book-check > span")[${i}].getBoundingClientRect();return {x:r.left+21,y:r.top+21}})()`,
    );
  const checkWidth = async () =>
    assert.equal(
      await evaluate(
        "document.querySelector('main').scrollWidth <= innerWidth",
      ),
      true,
    );
  for (const [width, theme, lang] of [
    [1080, "paper_light", "id"],
    [390, "obsidian_dark", "en"],
    [320, "warm_sepia", "id"],
  ]) {
    await size(width);
    await run(`show("recap","${theme}","${lang}")`);
    await wait('document.querySelector(".hr-recap dd") !== null');
    await checkWidth();
    await run(
      'document.querySelector(".hr-recap footer .hr-btn-primary").click()',
    );
    await wait("!!document.querySelector('dialog[open]')");
    assert.equal(
      await evaluate(
        "document.querySelector('dialog').scrollWidth<=innerWidth",
      ),
      true,
    );
    await run(
      'document.querySelector("dialog header button").dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,key:"ArrowRight"}))',
    );
    assert.match(
      await evaluate(
        'document.querySelector(".hr-quote-stage [aria-live]").innerText',
      ),
      /2/,
    );
    assert.ok(
      await evaluate(
        "document.querySelector('dialog header').offsetHeight < 80",
      ),
    );
    await run('document.querySelector("dialog").close()');
    await run('document.querySelector(".hr-recap-period button").click()');
    assert.equal(
      await evaluate('document.querySelector("time").dateTime'),
      "2026-12-01",
    );
    await run(
      'document.querySelector(".hr-recap footer .hr-btn-ghost").click()',
    );
    assert.equal(
      await evaluate('document.querySelector("time").dateTime'),
      "2027-01-01",
    );
  }
  await size(1080);
  await run('show("shelf")');
  await click("Pilih buku");
  for (const [type, n] of [
    ["mousePressed", 0],
    ["mouseMoved", 3],
    ["mouseMoved", 2],
    ["mouseReleased", 2],
  ])
    await call("Input.dispatchMouseEvent", {
      type,
      ...(await hit(n)),
      button: "left",
      buttons: type === "mouseReleased" ? 0 : 1,
      clickCount: 1,
    });
  await wait("document.querySelectorAll('[aria-checked=true]').length===3");
  await click("Kelola rak");
  await run("window.fail='b1'");
  await click("Pindahkan", true);
  await wait("!document.querySelector('dialog')");
  assert.equal(await count(), 1);
  assert.deepEqual(
    await evaluate(
      "calls.filter(([c])=>c==='remove_book_from_shelf').map(([,a])=>a.bookId)",
    ),
    ["b0", "b2"],
  );
  assert.equal(
    await evaluate("calls.filter(([c])=>c==='list_books').length"),
    1,
  );
  await click("Pilih semua");
  assert.equal(await count(), 6);
  await click("Kosongkan pilihan");
  assert.equal(await count(), 0);
  await run(
    'document.querySelector(".hr-book-check").click();document.querySelector(".hr-book-check").focus()',
  );
  for (const [key, total] of [
    ["ArrowRight", 2],
    ["ArrowRight", 3],
    ["ArrowLeft", 2],
  ]) {
    await run(
      `document.activeElement.dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,key:"${key}",shiftKey:true}))`,
    );
    assert.equal(await count(), total);
  }
  await run(
    'document.querySelectorAll(".hr-book-check")[3].dispatchEvent(new MouseEvent("click",{bubbles:true,shiftKey:true}))',
  );
  assert.equal(await count(), 4);
  await run(
    'document.activeElement.dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,ctrlKey:true,key:"a"}))',
  );
  assert.equal(await count(), 6);
  await click("Pindahkan ke Sampah");
  await click("Pindahkan ke Sampah", true);
  await wait("!document.querySelector('dialog')");
  assert.deepEqual(
    await evaluate(
      "calls.filter(([c])=>c==='delete_book').map(([,a])=>[a.bookId,a.permanent])",
    ),
    Array.from({ length: 6 }, (_, i) => ["b" + i, false]),
  );
  await size(320);
  await call("Emulation.setTouchEmulationEnabled", { enabled: true });
  await run('show("trash")');
  await click("Pilih buku");
  for (const [type, n] of [
    ["touchStart", 0],
    ["touchMove", 2],
    ["touchEnd", null],
  ]) {
    await call("Input.dispatchTouchEvent", {
      type,
      touchPoints: n === null ? [] : [await hit(n)],
    });
  }
  await wait("document.querySelectorAll('[aria-checked=true]').length===3");
  await checkWidth();
  await click("Hapus Permanen");
  await click("Batal", true);
  assert.equal(await evaluate("calls.length"), 0);
  await click("Pulihkan");
  await click("Pulihkan", true);
  await wait("!document.querySelector('dialog')");
  assert.equal(
    await evaluate("calls.filter(([c])=>c==='restore_book').length"),
    3,
  );
  await run('button("Pilih buku").click()');
  await call("Input.dispatchTouchEvent", {
    type: "touchStart",
    touchPoints: [await hit(1)],
  });
  await call("Input.dispatchTouchEvent", {
    type: "touchMove",
    touchPoints: [await hit(3)],
  });
  await call("Input.dispatchTouchEvent", {
    type: "touchCancel",
    touchPoints: [],
  });
  await wait("document.querySelectorAll('[aria-checked=true]').length===0");
  await run('document.querySelector(".hr-book-check").click()');
  await click("Hapus Permanen");
  await click("Hapus Permanen", true);
  await wait("!document.querySelector('dialog')");
  assert.deepEqual(
    await evaluate(
      "calls.filter(([c])=>c==='delete_book').map(([,a])=>[a.bookId,a.permanent])",
    ),
    [["b0", true]],
  );
  for (const mode of ["pick", "results"]) {
    await run(`show("${mode}")`);
    await wait("!!button('Pilih buku')");
    await click("Pilih buku");
    await click("Pilih semua");
    assert.equal(await count(), 3);
    await checkWidth();
    await click("Kelola rak");
    await click("Tambahkan", true);
    await wait("calls.some(([c])=>c==='list_books')");
    assert.deepEqual(
      await evaluate(
        "calls.filter(([c])=>c==='assign_book_to_shelf').map(([,a])=>a.bookId)",
      ),
      mode === "pick" ? ["b0", "b1", "b2"] : ["b0", "b2", "b4"],
    );
  }
  await size(1080);
  await run('show("quote", "obsidian_dark")');
  await wait(
    "[...document.querySelectorAll('option')].some(o=>o.value==='Cinematic' && !o.disabled)",
  );
  for (const [format, template] of [
    ["9:16", "Cinematic"],
    ["4:5", "Editorial"],
    ["1:1", "Classic"],
    ["16:9", "Bookish"],
    ["4:5", "Signature"],
    ["9:16", "Minimal"],
  ]) {
    await run(`button("${format}").click();
      {const select=document.querySelector(".hr-quote-settings select");select.value="${template}";select.dispatchEvent(new Event("change",{bubbles:true}));}
      window.calls=[]`);
    await click("SVG");
    await wait("calls.some(([cmd])=>cmd==='save_binary_export')");
    const svg = Buffer.from(
      await evaluate(
        "calls.find(([cmd])=>cmd==='save_binary_export')[1].dataBase64",
      ),
      "base64",
    ).toString();
    const src = await evaluate(
      "document.querySelector('.hr-quote-preview img').src",
    );
    assert.equal(svg, decodeURIComponent(src.slice(src.indexOf(",") + 1)));
    assert.doesNotMatch(svg, /Halaman 493|37\.5%/);
    assert.match(svg, /Pulang Sebelum Hujan/);
    await click("Simpan PNG");
    await wait(
      "calls.some(([cmd,a])=>cmd==='save_binary_export'&&a.extension==='png')",
    );
    const png = await evaluate(
      "calls.find(([cmd,a])=>cmd==='save_binary_export'&&a.extension==='png')[1].dataBase64",
    );
    const bytes = Buffer.from(png, "base64");
    const sizeMatch = svg.match(/width="(\d+)" height="(\d+)"/);
    const dimensions = {
      "9:16": [1080, 1920],
      "4:5": [1080, 1350],
      "1:1": [1080, 1080],
      "16:9": [1920, 1080],
    };
    assert.deepEqual(sizeMatch.slice(1).map(Number), dimensions[format]);
    assert.equal(bytes.readUInt32BE(16), Number(sizeMatch[1]));
    assert.equal(bytes.readUInt32BE(20), Number(sizeMatch[2]));
  }
  await run("document.querySelector('dialog').close()");
  assert.deepEqual(errors, []);
});

// The same synthetic PDF and library are used across reader versions.
function fixture(pageCount) {
  const image = document.createElement("canvas");
  image.width = 720;
  image.height = 220;
  const context = image.getContext("2d");
  context.fillStyle = "white";
  context.fillRect(0, 0, 720, 220);
  context.fillStyle = "black";
  context.font = "36px Arial";
  ["The island library", "Buku dan pengetahuan", "Kehidupan di lautan"].forEach(
    (s, i) => context.fillText(s, 24, 55 + i * 60),
  );
  const jpeg = atob(image.toDataURL("image/jpeg", 0.96).split(",")[1]);
  const page =
    "BT /F 14 Tf 40 700 Td (The ocean and the history of our library [1].) Tj ET\n" +
    "q 360 0 0 110 40 540 cm /Im Do Q\n" +
    "BT /F 14 Tf 40 510 Td (Figure 1. The book collection.) Tj ET\n" +
    "q 50 350 150 95 re S 50 350 m 200 445 l S Q\n" +
    "BT /F 14 Tf 40 300 Td (x = a + b) Tj ET\n" +
    "BT /F 14 Tf 40 100 Td ([1] A local note for the reader.) Tj ET\n";
  const grid =
    [
      "q 1 0 0 1 40 438 cm",
      "0 0 300 78 re 100 0 m 100 78 l 200 0 m 200 52 l 0 52 m 300 52 l 100 26 m 300 26 l S",
      "BT /F 12 Tf 10 61 Td (Island) Tj ET",
      "BT /F 12 Tf 145 61 Td (Population) Tj ET",
      "BT /F 12 Tf 10 30 Td (Flores) Tj ET",
      "BT /F 12 Tf 110 35 Td (2024) Tj ET",
      "BT /F 12 Tf 210 35 Td (2025) Tj ET",
      "BT /F 12 Tf 110 9 Td (54) Tj ET",
      "BT /F 12 Tf 210 9 Td (71) Tj ET Q",
      "BT /F 14 Tf 40 380 Td (E = mc) Tj /F 9 Tf 7 Ts (2) Tj ET",
      "BT /F 12 Tf 300 380 Td 0 Ts (Not part of the equation.) Tj ET",
      "q 90 300 m 135 300 l S Q",
      "BT /F 12 Tf 109 305 Td 0 Ts (a) Tj ET",
      "BT /F 12 Tf 109 285 Td 0 Ts (b) Tj ET",
      "q 30 220 75 50 re S 130 220 75 50 re S 105 245 m 130 245 l S Q",
      "BT /F 12 Tf 40 175 Td 0 Ts (Final paragraph.) Tj ET",
    ].join("\n") + "\n";
  const contents = new URLSearchParams(location.search).has("grid")
    ? grid
    : page;
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Resources << /Font << /F 4 0 R >> /XObject << /Im 6 0 R >> >> /Contents 5 0 R >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    "<< /Length " + contents.length + " >>\nstream\n" + contents + "endstream",
    "<< /Type /XObject /Subtype /Image /Width 720 /Height 220 /BitsPerComponent 8 /ColorSpace /DeviceRGB /Filter /DCTDecode /Length " +
      jpeg.length +
      " >>\nstream\n" +
      jpeg +
      "\nendstream",
  ];
  const numbered = new URLSearchParams(location.search).has("numbered");
  const kids = ["3 0 R"];
  for (let index = 1; index < pageCount; index++) {
    let description =
      index % 5 === 2 ? objects[2].replace("600 800", "800 600") : objects[2];
    if (numbered) {
      // Give each destination its own text and a grayscale swatch near the bottom.
      const payload =
        contents +
        "BT /F 16 Tf 180 55 Td (Page-" +
        index +
        "-end) Tj ET\nq " +
        (index / 255).toFixed(5) +
        " g 10 10 20 20 re f Q\n";
      objects.push(
        "<< /Length " +
          payload.length +
          " >>\nstream\n" +
          payload +
          "endstream",
      );
      description = description.replace(
        "/Contents 5 0 R",
        "/Contents " + objects.length + " 0 R",
      );
    }
    objects.push(description);
    kids.push(objects.length + " 0 R");
  }
  objects[1] =
    "<< /Type /Pages /Kids [" +
    kids.join(" ") +
    "] /Count " +
    pageCount +
    " >>";
  let pdf = "%PDF-1.4\n";
  const offsets = objects.map((obj, index) => {
    const offset = pdf.length;
    pdf += index + 1 + " 0 obj\n" + obj + "\nendobj\n";
    return String(offset).padStart(10, "0") + " 00000 n \n";
  });
  const start = pdf.length;
  pdf +=
    "xref\n0 " +
    (objects.length + 1) +
    "\n0000000000 65535 f \n" +
    offsets.join("") +
    "trailer\n<< /Root 1 0 R /Size " +
    (objects.length + 1) +
    " >>\nstartxref\n" +
    start +
    "\n%%EOF";
  return Uint8Array.from(pdf, (s) => s.charCodeAt(0));
}

export function setupPdf(useYomiriStore, pageCount) {
  const bytes = fixture(pageCount);
  const fetchAsset = window.fetch.bind(window);
  window.fetch = (input, options) => {
    const url = new URL(input.url ?? input, location.href);
    if (
      url.pathname === "/book/synthetic/raw" ||
      url.pathname === "/book/comparison/raw"
    ) {
      return Promise.resolve(
        new Response(bytes, {
          headers: {
            "Content-Type": "application/pdf",
            "Content-Length": String(bytes.length),
          },
        }),
      );
    }
    if (url.origin !== location.origin)
      return Promise.reject(new Error("External connection"));
    return fetchAsset(input, options);
  };
  const book = {
    id: "synthetic",
    title: "Local test",
    format: "pdf",
    layout: "fixed",
  };
  const tab = {
    bookId: book.id,
    currentSection: 0,
    session: {
      book,
      metadata: book,
      layout: "fixed",
      sections: Array.from({ length: pageCount }, (_, index) => ({
        index,
        href: "page-" + (index + 1),
        title: index ? String(index + 1) : "I",
      })),
      toc: [],
    },
  };
  useYomiriStore.setState({
    appInfo: { protocol_origin: location.origin },
    books: [
      book,
      {
        ...book,
        id: "comparison",
        title: "Second book",
        local_path: "fixture",
      },
    ],
    openTabs: [
      tab,
      {
        ...tab,
        bookId: "comparison",
        session: {
          ...tab.session,
          book: { ...book, id: "comparison", title: "Second book" },
        },
      },
    ],
  });
  return { book, tab, bytes };
}

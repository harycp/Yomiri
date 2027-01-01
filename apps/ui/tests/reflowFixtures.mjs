// Synthetic PDF.js inputs. Coordinates are top-down baselines in page units.
export function word(str, x, y, width = 180, size = 12, extra = {}) {
  return {
    str,
    width,
    height: size,
    transform: [size, 0, 0, size, x, 800 - y],
    ...extra,
  };
}

export function sampleDocument(numPages, itemsFor = article) {
  return {
    numPages,
    async getPage(n) {
      if (n < 1 || n > numPages) throw new Error("Invalid page");
      return {
        getViewport: () => ({
          rotation: 0,
          width: 600,
          height: 800,
          userUnit: 1,
          convertToViewportPoint: (x, y) => [x, 800 - y],
        }),
        getTextContent: async () => ({ items: itemsFor(n), styles: {} }),
      };
    },
  };
}

function article(n) {
  const items = [word("Buletin laut " + n, 40, 25)];
  for (let y = 90; y < 720; y += 16) {
    for (const x of [40, 320]) {
      items.push(word("Kolom", x, y, 35), word(String(x), x + 39, y, 19));
      items.push(word("ekologi laut dan perikanan.", x + 62, y, 158));
    }
  }
  return items;
}

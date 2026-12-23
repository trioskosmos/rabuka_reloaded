// Shared pasted-deck parser for the game-setup modal and the deck converter.
//
// Before this module the two pages each carried their own copy and disagreed
// about what they accepted (the converter only matched a suffix whitelist and
// the setup modal accepted any id containing '-'). This is the union of both,
// in one place, so a deck pasted into either page parses the same way.
//
// Accepted inputs, in priority order:
//   1. DeckLog HTML   <span title="ID : Name">…<span class="num">N</span>
//   2. Alternate DeckLog span shape (title=… followed by class="num")
//   3. Official site recipe HTML (<a href="…cardno=ID">…<span class="sheet">×N)
//   4. Plain text lines: "ID x N", "N x ID", or a bare "ID" / "ID name"
import { normalizeCode, extractCardId } from './card_utils.js';

/**
 * Parse pasted deck HTML/text into a { cardNo: quantity } map.
 * Returns null when nothing recognisable was found.
 */
export function parseDecklog(content) {
    const cards = {};
    let foundAny = false;
    const add = (id, qty) => {
        if (id && qty > 0) {
            cards[id] = (cards[id] || 0) + qty;
            foundAny = true;
        }
    };
    let m;

    // Pattern 1: DeckLog HTML <span title="ID : Name">…<span class="num">QTY</span>
    const decklogRe = /<span\s+title="([^"]+)"[^>]*>\s*<\/span>\s*<span[^>]*class="num"[^>]*>(\d+)<\/span>/g;
    while ((m = decklogRe.exec(content)) !== null) {
        add(extractCardId(m[1]), parseInt(m[2], 10));
    }

    // Pattern 2: alternative span structure with a plain title= attribute
    if (!foundAny) {
        const altRe = /title="([A-Za-z0-9!_?-]+(?:\s*:\s*[^"]+)?)"[\s\S]*?<span[^>]*class="num"[^>]*>(\d+)<\/span>/g;
        while ((m = altRe.exec(content)) !== null) {
            add(extractCardId(m[1]), parseInt(m[2], 10));
        }
    }

    // Pattern 3: Official Love Live site deck recipe format
    //   <a href="/cardlist/searchresults/?cardno=PL!N-bp3-030-L">
    //     <img …><span class="sheet"><span>×</span><span>2</span></span></a>
    if (!foundAny) {
        const officialRe = /<a[^>]*href="[^">]*cardno=([^"&>]+)[^">]*"[\s\S]*?<span class="sheet"><span>[×xX]<\/span><span>(\d+)<\/span><\/span><\/a>/gi;
        while ((m = officialRe.exec(content)) !== null) {
            add(normalizeCode(m[1]), parseInt(m[2], 10));
        }
    }

    // Pattern 4: plain text lines
    if (!foundAny) {
        for (const line of content.split(/\r?\n/)) {
            const t = line.trim();
            if (!t || t.startsWith('#') || t === 'undefined') continue;
            const qtyLast = t.match(/^(.+?)\s*[xX×]\s*(\d+)$/);
            const qtyFirst = t.match(/^(\d+)\s*[xX×]\s*(.+)$/);
            if (qtyLast) {
                add(normalizeCode(qtyLast[1]), parseInt(qtyLast[2], 10));
            } else if (qtyFirst) {
                add(normalizeCode(qtyFirst[2]), parseInt(qtyFirst[1], 10));
            } else {
                // Bare id, or id followed by a name: only ids with a '-' are
                // cards, so a stray word is not counted.
                const id = normalizeCode(t.split(/\s+/)[0]);
                if (id && id.includes('-')) add(id, 1);
            }
        }
    }

    if (!foundAny || Object.keys(cards).length === 0) return null;
    return cards;
}

/** Expand a { cardNo: quantity } map into one card number per entry. */
export function flattenDeck(cards) {
    const result = [];
    for (const [cardNo, qty] of Object.entries(cards)) {
        for (let i = 0; i < qty; i++) result.push(cardNo);
    }
    return result;
}

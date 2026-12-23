/**
 * Unit tests for the real LogFilter module.
 *
 * The old version of this file re-implemented applyFilters/getPhaseKey/
 * getEventIcon inline and tested those copies: the ui_logs.js it named no
 * longer exists, so it could pass while the shipped code changed. It now
 * imports web_ui/js/utils/LogFilter.js directly.
 *
 * Run with: node web_ui/js/tests/ui_logs.test.js
 * (Node >= 22 detects the ESM syntax; no package.json is needed.)
 */
import { LogFilter } from '../utils/LogFilter.js';

let testsPassed = 0;
let testsFailed = 0;

function assert(condition, message) {
    if (condition) {
        testsPassed++;
        console.log(`PASS ${message}`);
    } else {
        testsFailed++;
        console.error(`FAIL ${message}`);
    }
}

function describe(suiteName, fn) {
    console.log(`\n=== ${suiteName} ===`);
    fn();
}

// ============================================
// Default filter state
// ============================================
describe('default filter state', () => {
    LogFilter.resetFilters();
    const fs = LogFilter.filterState;
    assert(fs.eventTypes.has('PLAY'), 'Should include PLAY event type');
    assert(fs.eventTypes.has('ACTIVATE'), 'Should include ACTIVATE event type');
    assert(fs.players.has(0), 'Should include player 0');
    assert(fs.players.has(1), 'Should include player 1');
    assert(fs.searchText === '', 'Search text should be empty by default');
    assert(fs.selectedTurn === -1, 'Selected turn should be -1 (all) by default');
});

// ============================================
// applyFilters
// ============================================
describe('applyFilters', () => {
    LogFilter.resetFilters();
    const events = [
        { turn: 1, phase: 7, player_id: 0, event_type: 'PLAY', description: 'Test play' },
        { turn: 1, phase: 7, player_id: 1, event_type: 'ACTIVATE', description: 'Test activate' },
        { turn: 2, phase: 7, player_id: 0, event_type: 'TRIGGER', description: 'Test trigger' },
        { turn: 2, phase: 7, player_id: 1, event_type: 'EFFECT', description: 'Test effect' }
    ];

    LogFilter.filterState.eventTypes = new Set(['PLAY', 'ACTIVATE']);
    const filtered = LogFilter.applyFilters(events);
    assert(filtered.length === 2, 'Should filter to 2 events (PLAY, ACTIVATE)');
    assert(filtered[0].event_type === 'PLAY', 'First filtered event should be PLAY');
    assert(filtered[1].event_type === 'ACTIVATE', 'Second filtered event should be ACTIVATE');

    LogFilter.setSearchText('play');
    const searchFiltered = LogFilter.applyFilters(events);
    assert(searchFiltered.length === 1, 'Should find 1 event with "play" in description');
    assert(searchFiltered[0].event_type === 'PLAY', 'Found event should be PLAY');

    LogFilter.setSearchText('');
    LogFilter.filterState.eventTypes = new Set(['PLAY', 'ACTIVATE', 'TRIGGER', 'EFFECT']);
    LogFilter.setTurnFilter(2);
    const turnFiltered = LogFilter.applyFilters(events);
    assert(turnFiltered.length === 2, 'Turn 2 should keep 2 events');
    assert(turnFiltered.every(e => e.turn === 2), 'Turn filter should keep only turn 2');

    LogFilter.setTurnFilter(-1);
    LogFilter.filterState.players = new Set([1]);
    const playerFiltered = LogFilter.applyFilters(events);
    assert(playerFiltered.length === 2, 'Both player 1 events should survive');
    assert(playerFiltered.every(e => e.player_id === 1), 'Survivors belong to player 1');
});

// ============================================
// toggles and reset
// ============================================
describe('toggles and reset', () => {
    LogFilter.resetFilters();

    LogFilter.toggleEventType('PLAY');
    assert(!LogFilter.filterState.eventTypes.has('PLAY'), 'toggleEventType removes a set flag');
    LogFilter.toggleEventType('PLAY');
    assert(LogFilter.filterState.eventTypes.has('PLAY'), 'toggleEventType adds it back');

    LogFilter.togglePlayer(0);
    assert(!LogFilter.filterState.players.has(0), 'togglePlayer removes player 0');
    LogFilter.togglePlayer(0);
    assert(LogFilter.filterState.players.has(0), 'togglePlayer adds player 0 back');

    LogFilter.setSearchText('abc');
    LogFilter.setTurnFilter(3);
    LogFilter.resetFilters();
    assert(LogFilter.filterState.searchText === '', 'reset clears search text');
    assert(LogFilter.filterState.selectedTurn === -1, 'reset clears the turn filter');
    assert(LogFilter.filterState.eventTypes.size === 7, 'reset restores all event types');
    assert(LogFilter.filterState.players.size === 2, 'reset restores both players');
});

// ============================================
// Summary
// ============================================
console.log(`\n${testsPassed} passed, ${testsFailed} failed`);
if (testsFailed > 0) {
    process.exit(1);
}

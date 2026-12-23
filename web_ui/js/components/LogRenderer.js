import { State } from '../state.js';
import * as i18n from '../i18n/index.js';
import { Tooltips } from '../ui_tooltips.js';
import { TextEnricher } from '../utils/TextEnricher.js';
import { LogFilter } from '../utils/LogFilter.js';
import { PerformanceMonitor } from '../utils/PerformanceMonitor.js';
import { LogViewerModal } from '../modals/LogViewerModal.js';
import { ModalManager } from '../utils/ModalManager.js';
import { DOM_IDS } from '../constants_dom.js';
import { fixImg } from '../constants.js';
import { resolveCardImagePath, CardRenderer } from './CardRenderer.js';

const Phase = {
    RPS: 0, SETUP: 1, MULLIGAN_P1: 2, MULLIGAN_P2: 3,
    ACTIVE: 4, ENERGY: 5, DRAW: 6, MAIN: 7,
    LIVE_SET: 8, PERFORMANCE_P1: 9, PERFORMANCE_P2: 10, LIVE_RESULT: 11
};

// A structured entry is an ability resolution (as opposed to a pending trigger
// scan or a choice record) once its metadata has been committed in place.
// Reliable marker: AbilityResolution metadata carries neither `ability_index`
// (only TriggerEvaluation has it) nor a choice-specific `chosen`/`offered`/
// `offered_count`/`skip_allowed` field. `resolved` is intentionally NOT relied
// on: it is an Option that is omitted from JSON when None, so it cannot
// distinguish states.
function structEntryIsResolution(entry) {
    const meta = entry && entry.metadata;
    if (!meta || typeof meta !== 'object') return false;
    return !('ability_index' in meta)
        && !('chosen' in meta)
        && !('offered' in meta)
        && !('offered_count' in meta)
        && !('skip_allowed' in meta);
}

export const LogRenderer = {
    renderRuleLog: (containerId = 'rule-log') => {
        const ruleLogEl = document.getElementById(containerId);
        if (!ruleLogEl) return;

        const state = State.data;
        if (!state) return;

        const logData = state.rule_log || [];
        const structData = state.structured_log || [];
        const lastStruct = structData.length > 0 ? structData[structData.length - 1].text || '' : '';
        const logHash = logData.length + '|' + (logData.length > 0 ? logData[logData.length - 1] : '') + '|' + structData.length + '|' + lastStruct + '|' + (State.selectedTurn || -1) + '|' + State.currentLang;
        if (logHash === LogRenderer._lastLogHash && !State.showingFullLog) return;
        LogRenderer._lastLogHash = logHash;

        PerformanceMonitor.startPerfMeasure();

        const currentLang = State.currentLang;
        const showFriendlyAbilities = State.showFriendlyAbilities;
        const selectedTurn = State.selectedTurn || -1;
        const showingFullLog = State.showingFullLog;

        ruleLogEl.innerHTML = '';
        const fragment = document.createDocumentFragment();

        // === SECTION 1: Turn History ===
        const turnHistorySection = LogRenderer.renderTurnHistorySection(state, selectedTurn);
        if (turnHistorySection) {
            fragment.appendChild(turnHistorySection);
        }

        // === SECTION 3: Rule Log ===
        const ruleLogSection = LogRenderer.renderRuleLogSection(state, currentLang, showFriendlyAbilities, selectedTurn);
        if (ruleLogSection) {
            fragment.appendChild(ruleLogSection);
        }

        ruleLogEl.appendChild(fragment);
        if (!showingFullLog) ruleLogEl.scrollTop = 0;

        PerformanceMonitor.endPerfMeasure();
    },

    renderTurnHistorySection: (state, selectedTurn) => {
        if (!state) return null;
        const history = state.turn_history || state.turn_events || [];
        if (!history || history.length === 0) return null;

        const filteredHistory = LogFilter.applyFilters(history);

        if (filteredHistory.length === 0) return null;

        const section = document.createElement('div');
        section.className = 'log-section turn-history-section';

        const header = document.createElement('div');
        header.className = 'log-section-header';
        header.textContent = i18n.t('turn_history');
        section.appendChild(header);

        filteredHistory.forEach(event => {
            const entry = LogRenderer.createTurnEventElement(event);
            section.appendChild(entry);
        });

        PerformanceMonitor.recordEntryCount(filteredHistory.length);
        return section;
    },

    createTurnEventElement: (event) => {
        const entry = document.createElement('div');
        const typeClass = event.event_type ? event.event_type.toLowerCase() : 'generic';
        entry.className = `log-entry turn-event ${typeClass}`;

        const playerLabel = event.player_id === State.perspectivePlayer
            ? i18n.t('you')
            : i18n.t('opponent');

        const phaseKey = LogRenderer.getPhaseKey(event.phase);
        const phaseLabel = i18n.t(phaseKey);
        const eventIcon = LogRenderer.getEventIcon(event.event_type);

        entry.setAttribute('role', 'logentry');
        entry.setAttribute('aria-live', 'polite');
        entry.setAttribute('aria-label', `Turn ${event.turn}, ${phaseLabel}, ${playerLabel}: ${event.event_type} - ${event.description || ''}`);

        const card = event.card_id !== undefined ? Tooltips.findCardById(event.card_id) : null;
        let eventDesc = event.description || '';
        if ((event.event_type === 'TRIGGER' || event.event_type === 'EFFECT') && card && !State.showFriendlyAbilities) {
            const rawText = Tooltips.getEffectiveRawText(card);
            if (rawText) {
                eventDesc = rawText;
            }
        }

        const container = document.createElement('div');
        container.className = 'turn-event-hover-container';
        container.style.display = 'contents';
        Tooltips.attachCardData(container, card);

        if (eventDesc) container.setAttribute('data-text', eventDesc);
        if (event.card_name) container.setAttribute('data-card-name', event.card_name);

        const enrichedDesc = Tooltips.enrichAbilityText(eventDesc);

        container.innerHTML = `
            <span class="turn-badge" aria-label="Turn ${event.turn}">T${event.turn}</span>
            <span class="phase-badge" aria-label="Phase: ${phaseLabel}">${phaseLabel}</span>
            <span class="player-badge p${event.player_id}" aria-label="Player: ${playerLabel}">${playerLabel}</span>
            <span class="event-type" aria-label="Event type: ${event.event_type || 'Event'}">${eventIcon} ${event.event_type || 'Event'}</span>
            <span class="event-desc">${enrichedDesc}</span>
        `;
        entry.appendChild(container);

        return entry;
    },

    getPhaseKey: (phase) => {
        const perspectivePlayer = State.perspectivePlayer;
        // Handle string phase names from backend directly
        if (typeof phase === 'string') {
            if (phase === 'FirstAttackerPerformance') return perspectivePlayer === 0 ? 'perf_p1' : 'perf_p2';
            if (phase === 'SecondAttackerPerformance') return perspectivePlayer === 1 ? 'perf_p1' : 'perf_p2';
            return phase; // use the string directly as i18n key
        }
        // Fallback: numeric Phase constants
        switch (phase) {
            case Phase.ROCK_PAPER_SCISSORS: return 'RockPaperScissors';
            case Phase.MULLIGAN: 
            case Phase.MULLIGAN_P1: 
            case Phase.MULLIGAN_P2: return 'MulliganFirstAttacker';
            case Phase.ACTIVE: return 'Active';
            case Phase.ENERGY: return 'Energy';
            case Phase.DRAW: return 'Draw';
            case Phase.MAIN: return 'Main';
            case Phase.LIVE_SET:
            case Phase.LIVE_CARD_SET_FIRST_ATTACKER:
            case Phase.LIVE_CARD_SET_SECOND_ATTACKER: return 'LiveCardSetFirstAttacker';
            case Phase.FIRST_ATTACKER_PERFORMANCE: return perspectivePlayer === 0 ? 'perf_p1' : 'perf_p2';
            case Phase.SECOND_ATTACKER_PERFORMANCE: return perspectivePlayer === 1 ? 'perf_p1' : 'perf_p2';
            case Phase.LIVE_RESULT:
            case Phase.LIVE_VICTORY_DETERMINATION: return 'LiveVictoryDetermination';
            default: return String(phase);
        }
    },

    getEventIcon: (eventType) => {
        const icons = {
            'PLAY': '🃏', 'ACTIVATE': '⚡', 'TRIGGER': '🎯', 'EFFECT': '✨', 'RULE': '📜', 'YELL': '📣', 'PERFORMANCE': '🎤',
            'PHASE': '🔄', 'DRAW': '📥', 'SCORE': '📊', 'HEART': '💖', 'BATON': ' Baton', 'LIVE': '🎵'
        };
        return icons[eventType] || '•';
    },

    _lastLogHash: '',

    renderRuleLogSection: (state, currentLang, showFriendlyAbilities, selectedTurn) => {
        let logData = state.rule_log || [];
        let structData = state.structured_log || [];
        if (logData.length > 200) logData = logData.slice(-200);
        if (structData.length > 200) structData = structData.slice(-200);

        if (selectedTurn !== -1) {
            const turnStr = `[Turn ${selectedTurn}]`;
            logData = logData.filter(entry => entry.includes(turnStr));
            structData = structData.filter(e => e.turn === selectedTurn);
        }

        // Build lookup from log text to structured entry
        const structLookup = new Map();
        structData.forEach(s => structLookup.set(s.text, s));

        const section = document.createElement('div');
        section.className = 'log-section rule-log-section';

        const header = document.createElement('div');
        header.className = 'log-section-header';
        header.textContent = i18n.t('rule_log');
        section.appendChild(header);

        // Jyouji (constant/常時) ability status bar at the top of the log
        //
        // ════ Texticon / status bar notes ════
        //
        // This status bar shows 常時 abilities scanned by
        // recalculate_constants() from the card's original abilities.
        //
        // Gained abilities from gain_ability() with constant trigger
        // are NOT included here — they are tracked via bonus_triggers
        // on the card display instead (CardRenderer.renderCardBonuses).
        //
        // The ability text in each pill is enriched by
        // TextEnricher.enrichAbilityText(), which renders {{jyouji.png}}
        // etc. as texticon images.
        //
        const constantStatuses = state.constant_ability_statuses || [];
        if (constantStatuses.length > 0) {
            const jyoujiBar = document.createElement('div');
            jyoujiBar.className = 'jyouji-status-bar';
            jyoujiBar.innerHTML = `<span class="jyouji-bar-label">⚡ ${i18n.t('constant')}:</span> `;
            constantStatuses.forEach((cs, idx) => {
                const allMet = cs.all_conditions_met;
                const icon = allMet ? '🟢' : '🔴';
                const zoneLabel = cs.zone === 'stage' ? 'S' : cs.zone === 'live_card_zone' ? 'L' : '?';
                jyoujiBar.innerHTML += `<span class="jyouji-pill ${allMet ? 'active' : 'inactive'}" title="${Tooltips.enrichAbilityText(cs.ability_text)}">
                    ${icon} ${cs.card_name} [${zoneLabel}]
                </span>`;
                if (idx < constantStatuses.length - 1) jyoujiBar.innerHTML += ' ';
            });
            section.appendChild(jyoujiBar);
        }

        if (logData.length === 0) {
            const emptyMsg = document.createElement('div');
            emptyMsg.className = 'log-empty-message';
            emptyMsg.textContent = i18n.t('no_logs') || 'No log entries yet';
            section.appendChild(emptyMsg);
            return section;
        }

        let groupedLogs = [];
        let currentGroup = null;
        let currentAbGroup = null;
        let currentSnapshot = null;

        const flushAbGroup = () => {
            if (currentAbGroup) {
                groupedLogs.push({ type: 'ability_debug', ...currentAbGroup });
                currentAbGroup = null;
            }
        };

        const flushSnapshot = () => {
            if (currentSnapshot) {
                groupedLogs.push({ type: 'snapshot', ...currentSnapshot });
                currentSnapshot = null;
            }
        };

        const logArray = [...logData].filter(e => !e.match(/Performance:/));
        logArray.reverse();
        logArray.forEach((entry, revIdx) => {
            const idMatch = entry.match(/\[Turn \d+\] \[ID: (\d+)\] (.*)/);
            const executionId = idMatch ? idMatch[1] : null;
            const body = idMatch ? idMatch[2] : entry.replace(/^\[Turn \d+\]\s*/, '');
            const turnMatch = entry.match(/^\[Turn \d+\]/);
            const turnPrefix = turnMatch ? turnMatch[0] : "";

            if (executionId) {
                flushAbGroup();
                flushSnapshot();
                if (!currentGroup || currentGroup.id !== executionId) {
                    currentGroup = { id: executionId, entries: [], turnPrefix };
                    groupedLogs.push(currentGroup);
                }
                currentGroup.entries.push(body);
            } else if (body.startsWith('[AB]')) {
                flushAbGroup();
                flushSnapshot();
                currentGroup = null;
                const abLine = body.replace(/^\[AB\]\s*/, '');
                if (/^ABILITY\s/.test(abLine)) {
                    flushAbGroup();
                    const cardMatch = abLine.match(/^ABILITY\s+"([^"]+)"/);
                    currentAbGroup = {
                        cardName: cardMatch ? cardMatch[1] : '',
                        header: abLine,
                        entries: [],
                        turnPrefix
                    };
                } else if (currentAbGroup) {
                    currentAbGroup.entries.push(abLine);
                }
            } else if (body.includes('Performance ──') || (currentSnapshot && body.startsWith(' '))) {
                // Snapshot block: header starts a new block, indented lines continue it
                flushAbGroup();
                currentGroup = null;
                if (body.includes('Performance ──')) {
                    flushSnapshot();
                    currentSnapshot = { header: body, entries: [], turnPrefix };
                } else if (currentSnapshot) {
                    currentSnapshot.entries.push(body);
                } else {
                    groupedLogs.push({ entry, body, turnPrefix, structEntry: structLookup.get(entry) || null });
                }
            } else {
                flushAbGroup();
                flushSnapshot();
                currentGroup = null;
                groupedLogs.push({ entry, body, turnPrefix, structEntry: structLookup.get(entry) || null });
            }
        });
        flushAbGroup();
        flushSnapshot();

        // Merge structured entries with rule_log groups in turn-descending
        // order (newest turn first), preserving original order within each turn.
        const STRUCT = ['ability_resolution', 'trigger_evaluation', 'choice_offered', 'choice_resolved'];
        const structEntries = (state.structured_log || []).filter(
            e => STRUCT.includes(e.category) && e.metadata
        );
        // Turns that have a structured choice_resolved entry: their raw
        // "[choice] resolved: ..." rule_log line is a duplicate rendered
        // properly by the choice block, so the English raw line is dropped.
        const resolvedTurns = new Set(
            structEntries.filter(e => e.category === 'choice_resolved').map(e => e.turn || 0)
        );
        const isRawChoiceLine = (g) => {
            const body = g.body || g.entry || '';
            if (/^\[choice\]/i.test(body.trim())) return true;
            const entries = g.entries || [];
            return entries.length > 0 && entries.every(e => /^\[choice\]/i.test(String(e).trim()));
        };
        const merged = [];
        groupedLogs.forEach((g, idx) => {
            const turnMatch = (g.turnPrefix || g.entry || g.header || '').match(/Turn (\d+)/i);
            const turn = turnMatch ? parseInt(turnMatch[1], 10) : 0;
            if (isRawChoiceLine(g) && resolvedTurns.has(turn)) return; // dup of structured choice
            merged.push({ turn, order: idx, type: 'rule', data: g });
        });
        structEntries.forEach((e, idx) => {
            merged.push({ turn: e.turn || 0, order: idx, type: e.category, data: e });
        });
        merged.sort((a, b) => b.turn - a.turn || a.order - b.order);

        // Unresolved trigger scans (result "pending", not yet committed) are
        // engine internals, not player-facing log content — skip them instead
        // of showing "結果: 条件評価待ち" rows.
        const isPendingScan = (data) => {
            const meta = data && data.metadata;
            return !!meta && meta.result === 'pending' && !meta.resolved;
        };

        merged.forEach(entry => {
                if (entry.type === 'rule') {
                    const g = entry.data;
                    if (g.type === 'snapshot') {
                        section.appendChild(LogRenderer.createSnapshotBlock(g, currentLang, showFriendlyAbilities));
                    } else if (g.type === 'ability_debug') {
                        section.appendChild(LogRenderer.createAbilityDebugBlock(g, currentLang, showFriendlyAbilities));
                    } else if (g.entries) {
                        section.appendChild(LogRenderer.createGroupedLogBlock(g, currentLang, showFriendlyAbilities));
                    } else {
                        section.appendChild(LogRenderer.createStandaloneLogEntry(g, currentLang, showFriendlyAbilities));
                    }
                } else if (structEntryIsResolution(entry.data)) {
                    // Committed in place: category may still be trigger_evaluation,
                    // but metadata is now an AbilityResolution — render as resolved.
                    const block = LogRenderer.createAbilityResolutionBlock(entry.data, currentLang, showFriendlyAbilities);
                    if (block) section.appendChild(block);
                } else if (entry.type === 'trigger_evaluation') {
                    if (isPendingScan(entry.data)) return;
                    const block = LogRenderer.createTriggerEvaluationBlock(entry.data, currentLang, showFriendlyAbilities);
                    if (block) section.appendChild(block);
                } else if (entry.type === 'choice_resolved' || entry.type === 'choice_offered') {
                    const block = LogRenderer.createChoiceBlock(entry.data, currentLang, showFriendlyAbilities);
                    if (block) section.appendChild(block);
                }
            });

        PerformanceMonitor.recordEntryCount(merged.length);
        return section;
    },

    createAbilityResolutionBlock: (entry, currentLang, showFriendlyAbilities) => {
        const meta = entry.metadata;
        if (!meta || !meta.items) return null;

        const blockDiv = document.createElement('div');
        blockDiv.className = 'log-group-block ability-resolution-block';

        // Header
        const headerDiv = document.createElement('div');
        headerDiv.className = 'log-entry ability group-header';
        const resultClass = meta.result === 'success' ? 'ability-pass' : 'ability-fail';
        const resultIcon = meta.result === 'success' ? '✓' : '✗';
        const TRIGGER_ICONS = { debut: 'toujyou', live_start: 'live_start', live_success: 'live_success', activation: 'kidou', auto: 'jidou', constant: 'jyouji' };
        const triggerText = meta.trigger || '?';
        const triggerIcon = TRIGGER_ICONS[triggerText] || '';
        const triggerImg = triggerIcon ? `<img src="img/texticon/${triggerIcon}.png" class="heart-mini-icon" title="${triggerText}" style="width:14px;height:14px;vertical-align:middle;">` : '';
        const ZONE_LABELS = { 'stage': i18n.t('zone_stage'), 'live_card_zone': i18n.t('zone_live_card'), 'success_live_card_zone': i18n.t('zone_success_live') };
        const zoneLabel = ZONE_LABELS[meta.zone] || meta.zone || '';
        const cardName = entry.source_card_name || meta.card_name || '';
        const playerLabel = entry.player_label || '';
        headerDiv.innerHTML = `
            <div class="log-entry-icon"> </div>
            <div class="log-entry-content">
                <span class="${resultClass}">${resultIcon}</span>
                <strong>${cardName}</strong>
                <span class="ability-player">${playerLabel}</span>
                ${zoneLabel ? `<span class="ability-zone">[${zoneLabel}]</span>` : ''}
                ${triggerImg}
            </div>
            <div class="log-group-toggle">▼</div>
        `;
        blockDiv.appendChild(headerDiv);

        // Details
        const detailsContainer = document.createElement('div');
        detailsContainer.className = 'log-group-details';
        detailsContainer.style.display = 'block';

        // Show ability text at the top (enriched for texticons)
        if (meta.ability_text) {
            const abilityTextDiv = document.createElement('div');
            abilityTextDiv.className = 'log-entry effect detail ability-full-text';
            abilityTextDiv.innerHTML = Tooltips.enrichAbilityText(LogRenderer._enrichAbilityFromCard(meta.ability_text, entry));
            detailsContainer.appendChild(abilityTextDiv);
        }

        meta.items.forEach(item => {
            LogRenderer._renderAbilityLogItem(item, detailsContainer);
        });

        blockDiv.appendChild(detailsContainer);

        // Toggle on click
        headerDiv.style.cursor = 'pointer';
        headerDiv.onclick = () => {
            const isHidden = detailsContainer.style.display === 'none';
            detailsContainer.style.display = isHidden ? 'block' : 'none';
            headerDiv.querySelector('.log-group-toggle').textContent = isHidden ? '▼' : '▶';
        };

        return blockDiv;
    },

    // Zone tokens as emitted by the engine's choice labels ("[discard] ...",
    // "candidates from hand", ...) mapped to translated zone names.
    _choiceZoneLabel: (token) => {
        if (!token) return '';
        const key = 'zone_' + String(token).trim().toLowerCase().replace(/[^a-z_]/g, '');
        const label = i18n.t(key);
        return label === key ? String(token) : label;
    },

    _choiceCardTypeLabel: (token) => {
        if (!token) return '';
        const norm = String(token).trim().toLowerCase().replace(/_card$/, '');
        const key = 'card_type_' + norm;
        const label = i18n.t(key);
        return label === key ? String(token) : label;
    },

    // Prompt in the player's language. New entries carry prompt/prompt_ja
    // from the engine; legacy entries only have the English description
    // baked into offered[0], translated via choice_descriptions.
    _choicePrompt: (meta, offered) => {
        const isJp = State.currentLang !== 'en';
        if (isJp && meta.prompt_ja) return meta.prompt_ja;
        if (!isJp && meta.prompt) return meta.prompt;
        const fallback = isJp ? (meta.prompt_ja || meta.prompt) : (meta.prompt || meta.prompt_ja);
        if (fallback && i18n.translateChoiceDescription) {
            const translated = i18n.translateChoiceDescription(fallback);
            if (translated && translated !== fallback) return translated;
        }
        if (fallback) return fallback;
        // Legacy: derive from the first offered line.
        const first = (offered && offered[0]) || '';
        const m = first.match(/^\[([^\]]+)\]\s*select\s+\d+\s+card\(s\):\s*(.*)$/i);
        const desc = m ? m[2] : first.replace(/^\s*\(skip[^)]*\)\s*$/i, '');
        if (desc && i18n.translateChoiceDescription) {
            return i18n.translateChoiceDescription(desc) || desc;
        }
        return desc || i18n.t('choice_default_prompt');
    },

    // Split raw engine offered lines into { headerZone, headerDesc, typeLine,
    // options } so formatting lines (type:/skip_allowed) never render as
    // if they were pickable options.
    _parseChoiceOffered: (offered) => {
        const lines = Array.isArray(offered) ? offered : [];
        let headerZone = '';
        let headerDesc = '';
        let typeLine = '';
        const options = [];
        lines.forEach((raw, idx) => {
            const line = String(raw);
            const trimmed = line.trim();
            if (/^\(skip/i.test(trimmed)) return; // footer -> header badge
            if (idx === 0) {
                const m = line.match(/^\[([^\]]+)\]\s*select\s+\d+\s+card\(s\):\s*(.*)$/i);
                if (m) {
                    headerZone = m[1];
                    headerDesc = (m[2] || '').trim();
                    return;
                }
                if (/^type\s*:/i.test(trimmed)) {
                    const tok = trimmed.split(':')[1];
                    typeLine = tok ? tok.trim() : '';
                    return;
                }
                if (trimmed.startsWith('- ') || line.startsWith('  -')) {
                    options.push(trimmed.replace(/^-\s*/, ''));
                    return;
                }
                headerDesc = trimmed;
                return;
            }
            if (/^type\s*:/i.test(trimmed)) {
                const tok = trimmed.split(':').slice(1).join(':');
                typeLine = (tok || '').trim();
                return;
            }
            if (trimmed.startsWith('- ') || line.startsWith('  -') || trimmed.startsWith('-')) {
                options.push(trimmed.replace(/^-\s*/, ''));
                return;
            }
            if (trimmed) headerDesc = headerDesc ? headerDesc + ' / ' + trimmed : trimmed;
        });
        return { headerZone, headerDesc, typeLine, options };
    },

    _choiceChosenLabel: (name) => {
        if (/^skip$/i.test(String(name || '').trim())) return i18n.t('skip');
        return String(name);
    },

    createChoiceBlock: (entry, currentLang, showFriendlyAbilities) => {
        const meta = entry.metadata || {};
        const isResolved = entry.category === 'choice_resolved';
        const isOwnChoice = entry.player_label === `p${State.perspectivePlayer + 1}`;
        const blockDiv = document.createElement('div');
        blockDiv.className = 'log-group-block choice-resolved-block';

        const offered = meta.offered || [];
        const parsed = LogRenderer._parseChoiceOffered(offered);
        const prompt = LogRenderer._choicePrompt(meta, offered);
        const count = isResolved
            ? (meta.offered_count ?? parsed.options.length)
            : (parsed.options.length || meta.offered_count || 0);
        const skipAllowed = !!meta.skip_allowed;

        const headerDiv = document.createElement('div');
        headerDiv.className = 'log-entry ability group-header';
        const kindLabel = i18n.t(isResolved ? 'choice_resolved' : 'choice_offered');
        const countBadge = isOwnChoice && count > 0
            ? `<span class="choice-result">${i18n.t('choice_pick_of', { count })}</span>`
            : '';
        const skipBadge = isOwnChoice
            ? `<span class="choice-skip ${skipAllowed ? 'allowed' : 'denied'}">${skipAllowed ? i18n.t('choice_skip_allowed') : i18n.t('choice_no_skip')}</span>`
            : '';
        const resolvedBadge = isResolved
            ? `<span class="choice-result">${meta.skipped ? '⤼ ' + i18n.t('skip') : ''}</span>`
            : '';
        headerDiv.innerHTML = `
            <div class="log-entry-icon"></div>
            <div class="log-entry-content">
                <span class="ability-visual">⚖</span>
                <strong>${kindLabel}</strong>
                <span class="choice-prompt">${Tooltips.enrichAbilityText(prompt)}</span>
                ${countBadge}${skipBadge}${resolvedBadge}
            </div>
            <div class="log-group-toggle">▼</div>
        `;
        blockDiv.appendChild(headerDiv);

        const detailsContainer = document.createElement('div');
        detailsContainer.className = 'log-group-details';

        if (parsed.headerZone) {
            const zoneRow = document.createElement('div');
            zoneRow.className = 'log-choice-zone';
            zoneRow.textContent = LogRenderer._choiceZoneLabel(parsed.headerZone);
            detailsContainer.appendChild(zoneRow);
        }
        if (parsed.headerDesc && parsed.headerDesc !== prompt) {
            const descRow = document.createElement('div');
            descRow.className = 'log-choice-desc';
            const translated = (i18n.translateChoiceDescription && i18n.translateChoiceDescription(parsed.headerDesc)) || parsed.headerDesc;
            descRow.innerHTML = Tooltips.enrichAbilityText(translated);
            detailsContainer.appendChild(descRow);
        }
        if (parsed.typeLine) {
            const typeRow = document.createElement('div');
            typeRow.className = 'log-choice-type';
            typeRow.textContent = i18n.t('choice_type', { type: LogRenderer._choiceCardTypeLabel(parsed.typeLine) });
            detailsContainer.appendChild(typeRow);
        }

        const visibleOptions = isResolved ? [] : parsed.options;
        if (isOwnChoice && visibleOptions.length) {
            const box = document.createElement('div');
            box.className = 'log-choice-box';
            const label = document.createElement('div');
            label.className = 'log-choice-label';
            label.textContent = i18n.t('offered');
            box.appendChild(label);
            const ul = document.createElement('ul');
            ul.className = 'log-choice-options';
            visibleOptions.slice(0, 12).forEach(o => {
                const li = document.createElement('li');
                li.className = 'log-choice-option';
                li.innerHTML = Tooltips.enrichAbilityText(LogRenderer._choiceChosenLabel(o));
                ul.appendChild(li);
            });
            box.appendChild(ul);
            if (visibleOptions.length > 12) {
                const more = document.createElement('div');
                more.className = 'log-choice-more';
                more.textContent = i18n.t('choice_more', { count: visibleOptions.length - 12 });
                box.appendChild(more);
            }
            detailsContainer.appendChild(box);
        }

        if (isResolved && isOwnChoice) {
            const chosenRow = document.createElement('div');
            chosenRow.className = 'log-choice-picked';
            const picked = (meta.chosen || []).map(LogRenderer._choiceChosenLabel).join(', ')
                || (meta.skipped ? i18n.t('skip') : i18n.t('choice_picked_none'));
            chosenRow.innerHTML = `<strong>${i18n.t('chosen')}:</strong> ${picked}`;
            detailsContainer.appendChild(chosenRow);
        }

        blockDiv.appendChild(detailsContainer);
        return blockDiv;
    },

    createTriggerEvaluationBlock: (entry, currentLang, showFriendlyAbilities) => {
        const meta = entry.metadata;
        if (!meta) return null;

        const blockDiv = document.createElement('div');
        blockDiv.className = 'log-group-block trigger-evaluation-block';

        const headerDiv = document.createElement('div');
        headerDiv.className = 'log-entry ability group-header';
        const TRIGGER_ICONS = { debut: 'toujyou', live_start: 'live_start', live_success: 'live_success', activation: 'kidou', auto: 'jidou', constant: 'jyouji' };
        const triggerText = meta.trigger || '?';
        const triggerIcon = TRIGGER_ICONS[triggerText] || '';
        const triggerImg = triggerIcon ? `<img src="img/texticon/${triggerIcon}.png" class="heart-mini-icon" title="${triggerText}" style="width:14px;height:14px;vertical-align:middle;">` : '';
        const zoneLabel = meta.zone === 'stage' ? i18n.t('zone_stage') : meta.zone === 'live_card_zone' ? i18n.t('zone_live_card') : meta.zone || '?';
        headerDiv.innerHTML = `
            <div class="log-entry-icon"> </div>
            <div class="log-entry-content">
                <span class="ability-scan">🔍</span>
                <strong>${entry.source_card_name || ''}</strong>
                <span class="ability-player">${entry.player_label || ''}</span>
                <span class="ability-zone">[${zoneLabel}]</span>
                ${triggerImg}
            </div>
            <div class="log-group-toggle">▼</div>
        `;
        blockDiv.appendChild(headerDiv);

        const detailsContainer = document.createElement('div');
        detailsContainer.className = 'log-group-details';
        detailsContainer.style.display = 'block';

        if (meta.resolved && meta.items && meta.items.length > 0) {
            // Show ability text if available
            if (meta.ability_text) {
                const abilityTextDiv = document.createElement('div');
                abilityTextDiv.className = 'log-entry effect detail ability-full-text';
                abilityTextDiv.innerHTML = Tooltips.enrichAbilityText(LogRenderer._enrichAbilityFromCard(meta.ability_text, entry));
                detailsContainer.appendChild(abilityTextDiv);
            }
            // Render condition/cost/effect items
            meta.items.forEach(item => {
                LogRenderer._renderAbilityLogItem(item, detailsContainer);
            });
            // Show final result
            const resultDiv = document.createElement('div');
            resultDiv.className = 'log-entry effect detail';
            const resultClass = meta.result === 'success' ? 'ability-pass' : 'ability-fail';
            const resultIcon = meta.result === 'success' ? '✓' : '✗';
            resultDiv.innerHTML = `<div class="ability-cond-row">
                <span class="ability-cond-icon ${resultClass}">${resultIcon}</span>
                <span class="ability-cond-text"><strong>${i18n.t('cond_result')}: ${meta.result}</strong></span>
            </div>`;
            detailsContainer.appendChild(resultDiv);
        } else if (meta.resolved && meta.items && meta.items.length === 0) {
            // Resolved but no detailed items (e.g. negated, skipped)
            if (meta.ability_text) {
                const abilityTextDiv = document.createElement('div');
                abilityTextDiv.className = 'log-entry effect detail ability-full-text';
                abilityTextDiv.innerHTML = Tooltips.enrichAbilityText(LogRenderer._enrichAbilityFromCard(meta.ability_text, entry));
                detailsContainer.appendChild(abilityTextDiv);
            }
            const resultDiv = document.createElement('div');
            resultDiv.className = 'log-entry effect detail';
            const resultClass = meta.result === 'success' ? 'ability-pass' : 'ability-fail';
            const resultIcon = meta.result === 'success' ? '✓' : '✗';
            const RESULT_LABELS = { 'skipped': i18n.t('result_skipped'), 'failure': i18n.t('result_failure'), 'position_fail': i18n.t('result_position_fail') };
            const resultLabel = RESULT_LABELS[meta.result] || meta.result;
            resultDiv.innerHTML = `<div class="ability-cond-row">
                <span class="ability-cond-icon ${resultClass}">${resultIcon}</span>
                <span class="ability-cond-text"><strong>${i18n.t('cond_result')}: ${resultLabel}</strong></span>
                ${meta.error ? `<span class="ability-cond-detail">(${meta.error})</span>` : ''}
            </div>`;
            detailsContainer.appendChild(resultDiv);
        } else {
            // Not yet resolved — show ability text if available
            if (meta.ability_text) {
                const abilityTextDiv = document.createElement('div');
                abilityTextDiv.className = 'log-entry effect detail ability-full-text';
                abilityTextDiv.innerHTML = Tooltips.enrichAbilityText(LogRenderer._enrichAbilityFromCard(meta.ability_text, entry));
                detailsContainer.appendChild(abilityTextDiv);
            }
            const pendingDiv = document.createElement('div');
            pendingDiv.className = 'log-entry effect detail';
            pendingDiv.innerHTML = `<span class="ability-cond-text">${i18n.t('cond_result')}: ${meta.result === 'pending' ? i18n.t('result_pending') : meta.result}</span>`;
            detailsContainer.appendChild(pendingDiv);
        }
        blockDiv.appendChild(detailsContainer);

        headerDiv.style.cursor = 'pointer';
        headerDiv.onclick = () => {
            const isHidden = detailsContainer.style.display === 'none';
            detailsContainer.style.display = isHidden ? 'block' : 'none';
            headerDiv.querySelector('.log-group-toggle').textContent = isHidden ? '▼' : '▶';
        };

        return blockDiv;
    },

    _enrichAbilityFromCard: (text, entry) => {
        if (!text || text.includes('{{')) return text;
        const srcCardId = entry.source_card_id ?? entry.metadata?.source_card_id ?? entry.metadata?.card_id;
        if (srcCardId == null || srcCardId === -1) return text;
        const srcCard = State.resolveCardData(srcCardId);
        if (!srcCard) return text;
        const fullText = TextEnricher.getEffectiveRawText(srcCard);
        return (fullText && fullText.includes('{{')) ? fullText : text;
    },

    _renderAbilityLogItem: (item, container) => {
        if (!item) return;
        const _t = (text) => {
            if (!text) return '';
            let result = text;
            if (result.includes('[[')) {
                result = result.replace(/\[\[([^\]]+)\]\]/g, (match, content) => {
                    const parts = content.split(":");
                    const key = parts[0];
                    const params = {};
                    for (let i = 1; i < parts.length; i++) {
                        const eqIdx = parts[i].indexOf("=");
                        if (eqIdx > 0) {
                            const k = parts[i].slice(0, eqIdx);
                            let v = parts[i].slice(eqIdx + 1);
                            if (v.startsWith("zone_") || v.startsWith("card_type_") || v.startsWith("trigger_") || v.startsWith("cost_skip_") || v.startsWith("result_")) {
                                v = i18n.t(v);
                            }
                            params[k] = v;
                        }
                    }
                    const translated = i18n.t(key, params);
                    return translated === key ? match : translated;
                });
            }
            return Tooltips.enrichAbilityText(result);
        };
        const e = (text) => Tooltips.enrichAbilityText(text || '');
        const ACTION_LABELS = {
            'move_cards': i18n.t('log_move'),
            'draw_card': i18n.t('log_draw_card') || 'Draw card',
            'gain_resource': i18n.t('log_gain_resource_label') || 'Gain resource',
            'change_state': i18n.t('log_change_state') || 'Change state',
            'modify_score': i18n.t('log_score_modify_label') || 'Modify score',
            'position_change': i18n.t('log_position_change'),
            'select': i18n.t('log_select'),
            'select_cards': i18n.t('log_select'),
            'look_at': i18n.t('log_look_at') || 'Look at cards',
            'reveal': i18n.t('log_reveal') || 'Reveal cards',
            'pay_energy': i18n.t('log_pay_energy') || 'Pay energy',
            'look_and_select': i18n.t('log_look_and_select') || 'Look and select',
            'restriction': i18n.t('log_restriction'),
            'gain_ability': i18n.t('log_gain_ability'),
            'do_nothing': '',
            'sequential': '',
            'choice': i18n.t('log_choice') || 'Choose 1',
            'play_baton_touch': i18n.t('log_baton_touch') || 'Baton touch',
            'modify_required_hearts': i18n.t('log_required_hearts_label') || 'Modify required hearts',
            'activate_ability': i18n.t('log_activate_ability') || 'Activate ability',
            'set_card_identity': i18n.t('log_set_card_identity') || 'Set card identity',
            'set_blade_count': i18n.t('log_set_blade') || 'Set blade',
            'set_heart_type': i18n.t('log_set_heart_type'),
            'set_blade_type': i18n.t('log_set_blade_type'),
            'discard_until_count': i18n.t('log_discard_until'),
            'draw_until_count': i18n.t('log_draw_until') || 'Draw until count',
            'modify_cost': i18n.t('log_modify_cost') || 'Modify cost',
            'modify_yell_count': i18n.t('log_yell_count_label') || 'Modify yell count',
            'perform_yell': i18n.t('log_perform_yell') || 'Perform yell',
            're_yell': i18n.t('log_re_yell'),
            'specify_heart_color': i18n.t('log_heart_select'),
            'place_energy_under_member': i18n.t('log_energy_under'),
            'invalidate_ability': i18n.t('log_negate_ability'),
            'choose_target_player': i18n.t('log_choose_player') || 'Choose player',
            'repeat_procedure': i18n.t('log_repeat') || 'Repeat',
            'sequential_cost': '',
            'reveal_until_live_card': i18n.t('log_reveal_until_live') || 'Reveal until live card',
            'gain_ability_from_source': i18n.t('log_gain_ability_from_source'),
            'conditional_on_optional': '',
            'conditional_on_result': '',
            'conditional_alternative': '',
            'reduce_live_card_set_limit': i18n.t('log_reduce_live_limit') || 'Reduce live card set limit',
        };
        const describeEffectAction = (action) => ACTION_LABELS[action] || action;
        const div = document.createElement('div');
        div.className = 'log-entry effect detail ability-log-item';

        switch (item.kind || 'Condition') {
            case 'Condition': {
                const sub = item.children && item.children.length > 0;
                const iconChar = item.passed ? '✓' : '✗';
                let html = `<div class="ability-cond-row">
                    <span class="ability-cond-icon">${iconChar}</span>
                    <span class="ability-cond-text">${_t(item.text)}</span>
                </div>`;
                if (item.expectation || item.actual) {
                    html += `<div class="ability-cond-detail">
                        <span class="ability-label">${i18n.t('cond_expect')}:</span>
                        <span class="ability-value">${_t(item.expectation)}</span>
                        <span class="ability-label">${i18n.t('cond_actual')}:</span>
                        <span class="ability-value">${_t(item.actual)}</span>
                        <span class="ability-result ${item.passed ? 'pass' : 'fail'}">
                            ${iconChar}
                        </span>
                    </div>`;
                }
                if (sub) {
                    html += `<div class="ability-sub-items">`;
                    div.innerHTML = html;
                    container.appendChild(div);
                    item.children.forEach(child => {
                        LogRenderer._renderAbilityLogItem(child, container.lastChild || container);
                    });
                    const closeDiv = document.createElement('div');
                    closeDiv.className = 'ability-sub-close';
                    container.appendChild(closeDiv);
                    return;
                }
                div.innerHTML = html;
                break;
            }
            case 'Cost': {
                const iconChar = item.passed ? '✓' : '✗';
                div.innerHTML = `<div class="ability-cost-row">
                    <span class="ability-cond-icon"> </span>
                    <span class="ability-cond-text">${_t(item.text)}</span>
                    <span class="ability-label">${i18n.t('cond_expect')}:</span>
                    <span class="ability-value">${_t(item.expectation)}</span>
                    <span class="ability-label">${i18n.t('cond_actual')}:</span>
                    <span class="ability-value">${_t(item.actual)}</span>
                    <span class="ability-result ${item.passed ? 'pass' : 'fail'}">${iconChar}</span>
                </div>`;
                break;
            }
            case 'Effect': {
                const actionLabel = item.action ? describeEffectAction(item.action) : '';
                const effectText = item.text || actionLabel;
                const effectDetails = item.details || '';
                div.innerHTML = `<div class="ability-effect-row">
                    <span class="ability-cond-icon"> </span>
                    <span class="ability-cond-text">${_t(effectText)}</span>
                    ${effectDetails ? `<span class="ability-effect-detail">${_t(effectDetails)}</span>` : ''}
                </div>`;
                break;
            }
            case 'KeyValue': {
                const iconChar = item.passed ? '✓' : '✗';
                div.innerHTML = `<div class="ability-kv-row">
                    <span class="ability-cond-icon"> </span>
                    <span class="ability-cond-text">${_t(item.key)}: ${_t(item.value)}</span>
                    <span class="ability-result ${item.passed ? 'pass' : 'fail'}">${iconChar}</span>
                </div>`;
                break;
            }
            default: {
                div.textContent = JSON.stringify(item);
            }
        }
        container.appendChild(div);
    },

    createGroupedLogBlock: (group, currentLang, showFriendlyAbilities) => {
        const blockDiv = document.createElement('div');
        blockDiv.className = 'log-group-block';

        let headerEntry = group.entries[0];
        let detailEntries = group.entries.slice(1);

        const headerDiv = document.createElement('div');
        headerDiv.className = 'log-entry ability group-header clickable-log';
        headerDiv.setAttribute('data-group-id', group.id);
        headerDiv.setAttribute('data-log-type', 'ability_effect');

        const headerContent = LogRenderer.formatLogEntry(headerEntry, group.turnPrefix, currentLang, showFriendlyAbilities);
        const enrichedHeader = Tooltips.enrichAbilityText(headerContent);

        // Add modal viewer button for expanded reading
        const modalButton = `<button class="log-modal-btn" title="${i18n.t('view_expanded')}" data-action="open-log-viewer" data-value="${group.id}">◻</button>`;

        headerDiv.innerHTML = `
            <div class="log-entry-icon"></div>
            <div class="log-entry-content">${enrichedHeader}</div>
            ${detailEntries.length > 0 ? '<div class="log-group-toggle">▼</div>' : ''}
            ${modalButton}
        `;

        headerDiv.onclick = (e) => {
            if (e.target.closest('.log-modal-btn')) return;
            LogRenderer.onLogEntryClick('ability_effect', { body: group.entries.join('\n'), entry: headerEntry, id: group.id });
        };

        LogRenderer.enrichLogEntryWithCard(headerDiv, headerEntry, currentLang, showFriendlyAbilities);

        blockDiv.appendChild(headerDiv);

        // Headers are now non-clickable - use modal button for expanded view
        if (detailEntries.length > 0) {
            const detailsContainer = document.createElement('div');
            detailsContainer.className = 'log-group-details';

            detailEntries.forEach(detail => {
                const detailDiv = document.createElement('div');
                detailDiv.className = 'log-entry effect detail';
                const detailContent = LogRenderer.formatLogEntry(detail, "", currentLang, showFriendlyAbilities);
                const enrichedDetail = Tooltips.enrichAbilityText(detailContent);
                detailDiv.innerHTML = `
                    <div class="log-entry-icon"></div>
                    <div class="log-entry-content">${enrichedDetail}</div>
                `;
                detailsContainer.appendChild(detailDiv);
            });

            // Add full card ability text in details section
            const cardData = LogRenderer.resolveCardFromBody(headerEntry);
            if (cardData) {
                LogRenderer.appendFullAbility(detailsContainer, cardData);
            }

            blockDiv.appendChild(detailsContainer);
        }

        return blockDiv;
    },

    createStandaloneLogEntry: (group, currentLang, showFriendlyAbilities) => {
        const div = document.createElement('div');
        div.className = 'log-entry';

        const bodyContent = LogRenderer.formatLogEntry(group.body, group.turnPrefix, currentLang, showFriendlyAbilities);
        const enrichedBody = Tooltips.enrichAbilityText(bodyContent);

        const entryUpper = group.entry.toUpperCase();
        let entryType = 'generic';

        if ((entryUpper.includes("---") && entryUpper.includes("PHASE")) || entryUpper.includes("[ACTIVE PHASE]")) {
            div.classList.add('phase');
            entryType = 'phase';
        } else if (entryUpper.includes('PLAYS') || entryUpper.includes('MULLIGAN') || entryUpper.includes('SELECTED')) {
            div.classList.add('action');
            entryType = 'action';
        } else if (entryUpper.includes('EFFECT:') || entryUpper.includes('RULE')) {
            div.classList.add('effect');
            entryType = 'effect';
        } else if (entryUpper.includes('SCORE') || entryUpper.includes('PASS') || entryUpper.includes('FAIL')) {
            div.classList.add('score');
            entryType = 'score';
        } else if (entryUpper.includes('PERFORMANCE')) {
            div.classList.add('performance');
            entryType = 'performance';
        } else if (group.entry.includes('===')) {
            div.classList.add('turn');
            entryType = 'turn';
        } else if (entryUpper.includes('ハート') || entryUpper.includes('HEART') || entryUpper.includes('ブレード') || entryUpper.includes('BLADE')) {
            div.classList.add('effect');
            entryType = 'heart_effect';
        } else if (entryUpper.includes('能力') || entryUpper.includes('ABILITY') || entryUpper.includes('スコア') || entryUpper.includes('SCORE') || entryUpper.includes('コスト') || entryUpper.includes('COST')) {
            div.classList.add('effect');
            entryType = 'ability_effect';
        } else if (entryUpper.includes('[ACTIVATED]') || entryUpper.includes('[TRIGGERED]')) {
            div.classList.add('activated');
            entryType = 'activated';
        }

        div.setAttribute('data-log-type', entryType);
        div.setAttribute('data-log-body', group.body || '');
        div.classList.add('clickable-log');

        div.innerHTML = `
            <div class="log-entry-icon"></div>
            <div class="log-entry-content">${enrichedBody}</div>
        `;

        div.onclick = () => LogRenderer.onLogEntryClick(entryType, group);

        LogRenderer.enrichLogEntryWithCard(div, group.body, currentLang, showFriendlyAbilities);

        const cardData = LogRenderer.resolveCardFromBody(group.body);
        if (cardData && !group.entry.includes('Mulligan') && !group.entry.includes('PLAYS')) {
            LogRenderer.appendFullAbility(div, cardData);
        }

        // Use structured log entry for richer card lookup
        if (!cardData && group.structEntry && group.structEntry.source_card_id != null) {
            const structuredCard = Tooltips.findCardById(group.structEntry.source_card_id);
            if (structuredCard) {
                LogRenderer.appendFullAbility(div, structuredCard);
            }
        }

        return div;
    },

    onLogEntryClick: (entryType, group) => {
        const body = group.body || group.entry || '';
        const turnMatch = body.match(/Turn (\d+)/i);
        const turn = turnMatch ? parseInt(turnMatch[1]) : -1;

        if (entryType === 'score' || entryType === 'performance' || body.includes('Score:') || body.includes('PASS') || body.includes('FAIL')) {
            document.dispatchEvent(new CustomEvent('opencode:show-performance', {
                detail: { turn, entry: body }
            }));
            return;
        }
        if (body.match(/reveals?\s+.+?\s+from/i)) {
            LogRenderer.showRevealedCardsModal();
            return;
        }
        if (entryType === 'effect' || entryType === 'ability_effect' || entryType === 'heart_effect' || entryType === 'generic') {
            document.dispatchEvent(new CustomEvent('opencode:show-log-detail', {
                detail: { entryType, body, groupId: group.id }
            }));
            return;
        }
    },

    createAbilityDebugBlock: (group, currentLang, showFriendlyAbilities) => {
        const blockDiv = document.createElement('div');
        blockDiv.className = 'log-group-block ability-debug-group';

        const cardName = group.cardName || '';
        const headerText = cardName
            ? `${group.turnPrefix} P1 activates ${cardName}'s ability`
            : `${group.turnPrefix} Ability evaluation`;

        const headerDiv = document.createElement('div');
        headerDiv.className = 'log-entry ability group-header ability-debug-header clickable-log';
        headerDiv.setAttribute('data-log-type', 'ability_debug');
        const hasDetails = group.entries.length > 0;
        const fullBody = group.entries.join('\n');
        headerDiv.innerHTML = `
            <div class="log-entry-icon">⚡</div>
            <div class="log-entry-content">${headerText}</div>
            ${hasDetails ? '<div class="log-group-toggle">▼</div>' : ''}
        `;
        headerDiv.onclick = () => LogRenderer.onLogEntryClick('ability_effect', { body: fullBody, entry: headerText, id: group.id });
        blockDiv.appendChild(headerDiv);

        const cardData = State.resolveCardDataByName(cardName);
        if (cardData && cardData.card_no) {
            const imgPath = resolveCardImagePath(cardData.card_no);
            if (imgPath) {
                const img = document.createElement('img');
                img.src = imgPath;
                img.className = 'log-card-thumb ability-debug-thumb';
                img.alt = cardName;
                img.loading = 'lazy';
                headerDiv.insertBefore(img, headerDiv.firstChild);
            }
            Tooltips.attachCardData(headerDiv, cardData);
        }

        if (hasDetails) {
            const detailsContainer = document.createElement('div');
            detailsContainer.className = 'log-group-details ability-debug-details';

            group.entries.forEach(line => {
                const trimmed = line.trim();
                if (!trimmed) return;
                const div = document.createElement('div');
                div.className = 'log-entry effect detail';

                let icon = '•';
                let cls = '';

                if (/^TRIGGER\s/.test(trimmed)) {
                    icon = '⚡';
                    cls = 'ab-trigger';
                } else if (/^COND\s/.test(trimmed)) {
                    icon = '🔍';
                    cls = 'ab-cond';
                } else if (/^COST\s/.test(trimmed)) {
                    icon = '💠';
                    cls = 'ab-cost';
                } else if (/^EFFECT\s/.test(trimmed)) {
                    icon = '➜';
                    cls = 'ab-effect';
                } else {
                    icon = '•';
                }

                const text = trimmed.replace(/^(TRIGGER|COND|COST|EFFECT|ABILITY|TEXT)\s*/, '');
                const displayText = text || trimmed;

                div.innerHTML = `
                    <div class="log-entry-icon ${cls}">${icon}</div>
                    <div class="log-entry-content">${displayText}</div>
                `;
                detailsContainer.appendChild(div);
            });

            blockDiv.appendChild(detailsContainer);
        }

        return blockDiv;
    },

    createSnapshotBlock: (group, currentLang, showFriendlyAbilities) => {
        const blockDiv = document.createElement('div');
        blockDiv.className = 'log-group-block snapshot-block';

        const headerFormatted = LogRenderer.formatLogEntry(group.header, group.turnPrefix, currentLang, showFriendlyAbilities);
        const enriched = Tooltips.enrichAbilityText(headerFormatted);

        const headerDiv = document.createElement('div');
        headerDiv.className = 'log-entry snapshot-header clickable-log';
        headerDiv.setAttribute('data-log-type', 'performance');
        const allText = [group.header, ...(group.entries || [])].join('\n');
        headerDiv.innerHTML = `
            <div class="log-entry-icon">📊</div>
            <div class="log-entry-content">${enriched}</div>
            <div class="log-group-toggle">▼</div>
        `;
        headerDiv.onclick = () => LogRenderer.onLogEntryClick('performance', { body: allText, entry: group.header });
        blockDiv.appendChild(headerDiv);

        const detailsContainer = document.createElement('div');
        detailsContainer.className = 'log-group-details snapshot-details';
        detailsContainer.style.display = 'block';

        (group.entries || []).forEach((line, i) => {
            const formatted = LogRenderer.formatLogEntry(line, '', currentLang, showFriendlyAbilities);
            if (!formatted.trim()) return;
            const div = document.createElement('div');
            div.className = 'log-entry effect detail snapshot-line';

            const isSubhead = line.match(/Yell\s*\(\d+\s*cards?\):/) || line.match(/Hearts breakdown|Total hearts|Base hearts|Yell hearts/);
            if (isSubhead) {
                div.classList.add('snapshot-subhead-line');
            }
            const isHeader = line.match(/Score:/);
            if (isHeader) {
                div.classList.add('snapshot-score-line');
            }

            div.innerHTML = `<div class="log-entry-icon"></div><div class="log-entry-content">${formatted}</div>`;
            detailsContainer.appendChild(div);
        });

        blockDiv.appendChild(detailsContainer);
        return blockDiv;
    },

    formatLogEntry: (body, turnPrefix, currentLang, showFriendlyAbilities) => {
        if (!body) return "";

        // Inline engine markers [[key:p1=v1,p2=v2]] (comma- or colon-separated
        // params). Shared helper translates the template AND the values
        // (trigger_*/zone_*/result_* keys plus bare PASS/FAIL/...) in both
        // languages, so raw `[[log_performance:...]]` never reaches the log.
        if (body.includes('[[') && i18n.translateLogMarkers) {
            body = i18n.translateLogMarkers(body);
        } else if (body.includes('[[')) {
            body = body.replace(/\[\[([^\]]+)\]\]/g, (match, content) => {
                const parts = content.split(/[:,]/);
                const key = parts[0].trim();
                const params = {};
                for (let i = 1; i < parts.length; i++) {
                    const eqIdx = parts[i].indexOf("=");
                    if (eqIdx > 0) {
                        const k = parts[i].slice(0, eqIdx).trim();
                        let v = parts[i].slice(eqIdx + 1).trim();
                        // Translate known value types: zones, card types, trigger names
                        if (v.startsWith("zone_") || v.startsWith("card_type_") || v.startsWith("rps_") || v.startsWith("trigger_") || v.startsWith("cost_skip_") || v.startsWith("result_") || v.startsWith("op_")) {
                            v = i18n.t(v);
                        }
                        params[k] = v;
                    }
                }
                const translated = i18n.t(key, params);
                // If translation returns the key itself (missing), keep the original [[...]] visible for debugging
                return translated === key ? match : translated;
            });
        }

        let displayText = body;
        let playerTag = "";

        // P1/P2 may sit directly against a translated marker
        // ("P1パフォーマンス:..."), so allow adjacency, not just spaces.
        if (/^P1(?=[\s\[]|$)|^\[P1\]/.test(body)) {
            playerTag = `<span class="log-p-badge p1">P1</span>`;
            displayText = displayText.replace(/^\[?P1\]?\s?/, '');
        } else if (/^P2(?=[\s\[]|$)|^\[P2\]/.test(body)) {
            playerTag = `<span class="log-p-badge p2">P2</span>`;
            displayText = displayText.replace(/^\[?P2\]?\s?/, '');
        }

        const abilityMatch = body.match(/\[TRIGGER:(\d+)\](.*?): (.*)/);
        const rustAbilityMatch = body.match(/(\[Rule .*?\]|\[Activated\]|\[Turn Start\]|\[Turn End\]|\[Triggered\])(.*?): (.*)/);

        if (abilityMatch || rustAbilityMatch) {
            const match = abilityMatch || rustAbilityMatch;
            let triggerLabel = "";
            let cardName = "";
            let pseudocode = "";

            if (abilityMatch) {
                const triggerId = parseInt(match[1]);
                cardName = match[2].trim();
                pseudocode = match[3].trim();
                triggerLabel = `[${triggerId}]`;
                if (translations[currentLang]?.triggers?.[triggerId]) {
                    triggerLabel = translations[currentLang].triggers[triggerId];
                }
            } else {
                triggerLabel = match[1].trim();
                cardName = match[2].trim();
                pseudocode = match[3].trim();
            }

            let translatedEffect = pseudocode;
            const shouldTranslate = (currentLang === 'en' || showFriendlyAbilities);

            if (shouldTranslate && window.translateAbility) {
                translatedEffect = window.translateAbility("EFFECT: " + pseudocode, currentLang);
                translatedEffect = translatedEffect.replace(/^.*?: /, '').replace(/^→ /, '');
            } else if (currentLang === 'jp' && !showFriendlyAbilities) {
                const srcCard = State.resolveCardDataByName(cardName);
                if (srcCard && (srcCard.original_text || srcCard.ability)) {
                    // Try to match the trigger label from the log to the correct ability block
                    const block = Tooltips.extractRelevantAbility(srcCard, triggerLabel);
                    translatedEffect = block || srcCard.original_text || srcCard.ability;
                }
            }

            let displayCardName = cardName;
            if (currentLang === 'en' && window.NAME_MAP && window.NAME_MAP[cardName]) {
                displayCardName = window.NAME_MAP[cardName];
            }

            displayText = `${triggerLabel} <strong>${displayCardName}</strong>: ${translatedEffect}`;
        }

        const mulliganMatch = body.match(/(Mulligan): (.*)/i);
        if (mulliganMatch) {
            const cardName = mulliganMatch[2].trim();
            let displayPhase = i18n.t('mulligan');
            let displayCardName = cardName;
            if (currentLang === 'en' && window.NAME_MAP && window.NAME_MAP[cardName]) {
                displayCardName = window.NAME_MAP[cardName];
            }
            displayText = `${displayPhase}: <strong>${displayCardName}</strong>`;
        }

        displayText = displayText.replace(/HEART_RED/g, '[Red]')
            .replace(/HEART_YELLOW/g, '[Yellow]')
            .replace(/HEART_GREEN/g, '[Green]')
            .replace(/HEART_BLUE/g, '[Blue]')
            .replace(/HEART_PURPLE/g, '[Purple]')
            .replace(/HEART_PINK/g, '[Pink]')
            .replace(/HEART_WILD/g, '[Wild]');

        // Enrich snapshot debug output (performance/snapshot format)
        displayText = LogRenderer.enrichSnapshotLine(displayText);

        return (turnPrefix ? `<span class="log-turn-prefix">${turnPrefix}</span> ` : "") + playerTag + displayText;
    },

    enrichSnapshotLine: (text) => {
        if (!text) return text;

        // Hearts breakdown formatting: [h00:N h01:N ...]
        if (text.match(/\[(h\d{2}:\d+(?:\s+h\d{2}:\d+)*)\]/)) {
            text = text.replace(/\[(h\d{2}:\d+(?:\s+h\d{2}:\d+)*)\]/g, (match, inner) => {
                const parts = inner.split(/\s+/);
                const icons = parts.map(p => {
                    const m = p.match(/h(\d{2}):(\d+)/);
                    if (!m) return p;
                    return `<img src="img/texticon/heart_0${parseInt(m[1])}.png" class="heart-mini-icon" title="${p}">${m[2]}`;
                }).join(' ');
                return `[${icons}]`;
            });
        }

        // Performance phase header: "── P1 Performance ──"
        if (text.includes('Performance ──') || text.includes('Performance──')) {
            const pMatch = text.match(/(P[12])/);
            const playerClass = pMatch ? pMatch[1].toLowerCase() : '';
            text = text.replace(/──\s*(P[12])\s*Performance\s*──/,
                `<span class="snapshot-section ${playerClass}">⚡ $1 Performance ⚡</span>`);
        }

        // "Score: N PASS" or "Score: N FAIL"
        if (text.match(/Score:\s*\d+\s*(PASS|FAIL)/)) {
            text = text.replace(/Score:\s*(\d+)\s*(PASS|FAIL)/,
                (m, score, result) => {
                    const cls = result === 'PASS' ? 'snapshot-score-pass' : 'snapshot-score-fail';
                    const icon = result === 'PASS' ? '✓' : '✗';
                    const label = i18n.t(result === 'PASS' ? 'result_pass' : 'result_fail');
                    return `<span class="${cls}"><img src="img/texticon/icon_score.png" class="heart-mini-icon"> ${i18n.t('score')}: <b>${score}</b> ${icon} ${label}</span>`;
                });
        }

        // "Live: Name need[...] filled[...] score +N → PASS/FAIL"
        if (text.startsWith('Live:')) {
            text = text.replace(/Live:\s+(.*?)\s+need\[(.*?)\]\s+filled\[(.*?)\]\s+spare\[(.*?)\]\s+score\s+\+?(\d+)\s*→\s*(PASS|FAIL)/,
                (m, name, needStr, filledStr, spareStr, score, result) => {
                    const cls = result === 'PASS' ? 'snapshot-live-pass' : 'snapshot-live-fail';
                    const icon = result === 'PASS' ? '✓' : '✗';
                    const label = i18n.t(result === 'PASS' ? 'result_pass' : 'result_fail');
                    const need = needStr.replace(/(h\d{2}):(\d+)/g,
                        (_, h, n) => `<img src="img/texticon/heart_0${parseInt(h.substring(1))}.png" class="heart-mini-icon">${n}`);
                    const filled = filledStr.replace(/(h\d{2}):(\d+)/g,
                        (_, h, n) => `<img src="img/texticon/heart_0${parseInt(h.substring(1))}.png" class="heart-mini-icon">${n}`);
                    const spare = spareStr.replace(/(h\d{2}):(\d+)/g,
                        (_, h, n) => `<img src="img/texticon/heart_0${parseInt(h.substring(1))}.png" class="heart-mini-icon">${n}`);
                    return `<span class="${cls}"><img src="img/texticon/icon_score.png" class="heart-mini-icon"> ${name} need[${need}] filled[${filled}] score+${score} ${icon}${label}</span>`;
                });
        }

        // "Stage: Name ★N ♥[h00:N ...]"
        if (text.match(/Stage:\s/)) {
            text = text.replace(/Stage:\s+(.*?)\s+(★\d+(?:\s*\(.*?\))?)\s*♥\[(.*?)\]/g,
                (m, name, starStr, heartStr) => {
                    const h = heartStr.replace(/(h\d{2}):(\d+)/g,
                        (_, hh, n) => `<img src="img/texticon/heart_0${parseInt(hh.substring(1))}.png" class="heart-mini-icon">${n}`);
                    return `<span class="snapshot-stage"><img src="img/texticon/icon_blade.png" class="heart-mini-icon"> ${name} ${starStr} ♥[${h}]</span>`;
                });
            // Also handle Stage without hearts
            text = text.replace(/Stage:\s+(.*?)\s+(★\d+(?:\s*\(.*?\))?)\s*$/g,
                (m, name, starStr) => {
                    return `<span class="snapshot-stage"><img src="img/texticon/icon_blade.png" class="heart-mini-icon"> ${name} ${starStr}</span>`;
                });
        }

        // "Yell (N cards):" heading
        if (text.match(/Yell\s*\(\d+\s*cards?\):/)) {
            text = text.replace(/(Yell\s*\(\d+\s*cards?\):)/, '<span class="snapshot-subhead">📋 $1</span>');
        }

        // Indented yell card line: "Name ♥[h00:N] ♪N ⎋N"
        if (text.match(/^\s{4}\S.*♥\[/) || text.match(/^\s{4}\S.*♪\d/)) {
            text = text.replace(/^\s{4}(.*?)\s*♥\[(.*?)\]\s*♪(\d+)\s*⎋(\d+)/,
                (m, name, heartStr, noteIcons, drawIcons) => {
                    const h = heartStr.replace(/(h\d{2}):(\d+)/g,
                        (_, hh, n) => `<img src="img/texticon/heart_0${parseInt(hh.substring(1))}.png" class="heart-mini-icon">${n}`);
                    return `<span class="snapshot-yell-card"><img src="img/texticon/icon_blade.png" class="heart-mini-icon"> ${name} ♥[${h}] ♪${noteIcons} ⎋${drawIcons}</span>`;
                });
            // Without heart
            text = text.replace(/^\s{4}(.*?)\s*♪(\d+)\s*⎋(\d+)/,
                (m, name, noteIcons, drawIcons) => {
                    return `<span class="snapshot-yell-card"><img src="img/texticon/icon_blade.png" class="heart-mini-icon"> ${name} ♪${noteIcons} ⎋${drawIcons}</span>`;
                });
        }

        // "Hearts breakdown:", "Total hearts:", "Base hearts:", "Yell hearts:"
        if (text.match(/^\s*(Hearts breakdown|Total hearts|Base hearts|Yell hearts):/)) {
            text = text.replace(/^\s*(Hearts breakdown|Total hearts|Base hearts|Yell hearts):/,
                '<span class="snapshot-label">$1:</span>');
        }

        // Ability bonus lines
        if (text.match(/^\s{4}Ability:/)) {
            text = text.replace(/^\s{4}Ability:\s+(.*?)\s+♥(\w+)\+(\d+)/,
                (m, source, colorStr, amount) => {
                    const hIdx = parseInt(colorStr.replace('heart', ''));
                    const icon = hIdx >= 0 && hIdx < 7
                        ? `<img src="img/texticon/heart_0${hIdx}.png" class="heart-mini-icon">`
                        : '♥';
                    return `<span class="snapshot-ability-bonus">↳ ${source} ${icon}+${amount}</span>`;
                });
            text = text.replace(/^\s{4}Ability:\s+(.*?)\s*★\+(\d+)/,
                (m, source, amount) => {
                    return `<span class="snapshot-ability-bonus">↳ ${source} <img src="img/texticon/icon_blade.png" class="heart-mini-icon">+${amount}</span>`;
                });
        }

        return text;
    },

    resolveCardFromBody: (body) => {
        if (!body) return null;
        const abilityMatch = body.match(/\[TRIGGER:\d+\]\s*(.*?):\s/);
        const rustAbilityMatch = body.match(/(\[Rule .*?\]|\[Activated\]|\[Turn Start\]|\[Turn End\]|\[Triggered\])\s*(.*?):\s/);
        const match = abilityMatch || rustAbilityMatch;
        let cardName = null;
        if (abilityMatch) {
            cardName = abilityMatch[1].trim();
        } else if (rustAbilityMatch) {
            cardName = rustAbilityMatch[2].trim();
        }
        if (!cardName) {
            const revealMatch = body.match(/reveals\s+(.+?)\s+from\s/i);
            if (revealMatch) {
                const names = revealMatch[1].split(',').map(n => n.trim()).filter(n => n);
                cardName = names[0] || null;
            }
        }
        if (!cardName) return null;
        const cardData = State.resolveCardDataByName(cardName) || State.resolveCardDataByName(cardName.replace(/^["']|["']$/g, ''));
        if (!cardData || !cardData.card_no) return null;
        return cardData;
    },

    getAllCardNamesFromBody: (body) => {
        if (!body) return [];
        const abilityMatch = body.match(/\[TRIGGER:\d+\]\s*(.*?):\s/);
        const rustAbilityMatch = body.match(/(\[Rule .*?\]|\[Activated\]|\[Turn Start\]|\[Turn End\]|\[Triggered\])\s*(.*?):\s/);
        if (abilityMatch || rustAbilityMatch) {
            const match = abilityMatch || rustAbilityMatch;
            const name = (abilityMatch ? match[1] : match[2]).trim();
            return name ? [name] : [];
        }
        const revealMatch = body.match(/reveals\s+(.+?)\s+from\s/i);
        if (revealMatch) {
            return revealMatch[1].split(',').map(n => n.trim()).filter(n => n);
        }
        return [];
    },

    enrichLogEntryWithCard: (entryEl, body, currentLang, showFriendlyAbilities) => {
        if (!entryEl || !body) return;
        const cardNames = LogRenderer.getAllCardNamesFromBody(body);
        if (cardNames.length === 0) return;

        const fragment = document.createDocumentFragment();
        cardNames.forEach(name => {
            const cardData = State.resolveCardDataByName(name) || State.resolveCardDataByName(name.replace(/^["']|["']$/g, ''));
            if (cardData && cardData.card_no) {
                const imgPath = resolveCardImagePath(cardData.card_no);
                if (imgPath) {
                    const img = document.createElement('img');
                    img.src = imgPath;
                    img.className = 'log-card-thumb log-revealed-thumb';
                    img.alt = cardData.name || name;
                    img.loading = 'lazy';
                    img.onclick = (e) => {
                        e.stopPropagation();
                        LogRenderer.showRevealedCardsModal();
                    };
                    fragment.appendChild(img);
                }
                if (!entryEl.dataset.cardId && cardData.id !== undefined) {
                    Tooltips.attachCardData(entryEl, cardData);
                }
            }
        });
        if (fragment.childNodes.length > 0) {
            entryEl.insertBefore(fragment, entryEl.firstChild);
        }
    },

    showRevealedCardsModal: () => {
        const s = State.data;
        if (!s) return;
        const title = document.getElementById(DOM_IDS.REVEALED_TITLE);
        const content = document.getElementById(DOM_IDS.REVEALED_CONTENT);
        if (!title || !content) return;

        const p1Cards = [];
        const p2Cards = [];

        const REVEAL_LABELS = { yell: 'Yell', re_yell: 'Re-Yell', ability: 'Ability', cost: 'Cost' };

        const addCard = (id, revealType, owner) => {
            // Only negative ids are the engine's "no card" sentinel (-1).
            // Card ids start at 0, so `id <= 0` hid the first card in the
            // database from the modal.
            if (id === null || id === undefined || id < 0) return;
            const bucket = owner === 1 ? p2Cards : p1Cards;
            if (bucket.some(e => e.id === id)) return;
            bucket.push({ id, source: REVEAL_LABELS[revealType] || revealType || 'Revealed' });
        };

        // Primary source: revealed_card_info (has card_id, reveal_type, owner)
        (s.revealed_card_info || []).forEach(e => {
            if (e.card_id !== undefined) addCard(e.card_id, e.reveal_type, e.owner);
        });

        // Cost-revealed cards
        (s.revealed_cost_card_info || []).forEach(e => {
            if (e.card_id !== undefined) addCard(e.card_id, e.reveal_type || 'cost', e.owner);
        });

        // Fallback: if no card_info, use raw arrays (owner unknown → active player)
        if (!p1Cards.length && !p2Cards.length) {
            const activeIsP1 = !s.active_player || s.active_player === 'player1' || s.active_player === 'p1';
            const fallbackOwner = activeIsP1 ? 0 : 1;
            (s.revealed_cards || []).forEach(id => addCard(id, 'ability', fallbackOwner));
            (s.revealed_cost_cards || []).forEach(id => addCard(id, 'cost', fallbackOwner));
        }

        const totalCount = p1Cards.length + p2Cards.length;

        const cardToHtml = (entry) => {
            const card = State.resolveCardData(entry.id);
            if (!card) return `<div class="revealed-card chip">ID:${entry.id}<span class="revealed-card-source">${entry.source}</span></div>`;
            const imgPath = resolveCardImagePath(card.card_no);
            const img = imgPath ? `<img src="${fixImg(imgPath)}" class="revealed-card-img" alt="${card.name}">` : '';
            return `<div class="revealed-card">${img}<span class="revealed-card-name">${card.name}</span><span class="revealed-card-source">${entry.source}</span></div>`;
        };

        if (!totalCount) {
            const relevantKeys = Object.keys(s).filter(k => /cheer|reveal|yell/i.test(k));
            const dump = relevantKeys.map(k => `<p><b>${k}:</b> ${JSON.stringify(s[k])}</p>`).join('');
            content.innerHTML = `<div style="padding:20px;"><h3 style="color:#f66;">No card IDs found</h3>${dump}</div>`;
            ModalManager.show(DOM_IDS.MODAL_REVEALED);
            return;
        }

        title.textContent = `Revealed Cards (${totalCount})`;

        let html = '<div class="revealed-two-column">';

        // P1 column
        html += '<div class="revealed-column">';
        html += '<div class="revealed-player-header">Player 1</div>';
        html += '<div class="revealed-grid">';
        p1Cards.forEach(entry => { html += cardToHtml(entry); });
        html += '</div></div>';

        // P2 column
        html += '<div class="revealed-column">';
        html += '<div class="revealed-player-header">Player 2</div>';
        html += '<div class="revealed-grid">';
        p2Cards.forEach(entry => { html += cardToHtml(entry); });
        html += '</div></div>';

        html += '</div>'; // .revealed-two-column

        content.innerHTML = html;
        ModalManager.show(DOM_IDS.MODAL_REVEALED);
    },

    appendFullAbility: (containerEl, cardData) => {
        if (!containerEl || !cardData) return;
        const rawAbility = Tooltips.getEffectiveRawText(cardData);
        if (!rawAbility || rawAbility.length < 5) return;

        const abilityDiv = document.createElement('div');
        abilityDiv.className = 'log-full-ability';
        const enriched = Tooltips.enrichAbilityText(rawAbility);
        abilityDiv.innerHTML = enriched;
        containerEl.appendChild(abilityDiv);
    },

    renderActiveAbilities: (containerId, abilities) => {
        const el = document.getElementById(containerId);
        if (!el || !abilities) return;
        el.innerHTML = abilities.map(a => {
            const cardIdAttr = a.source_card_id !== undefined ? `data-card-id="${a.source_card_id}"` : '';
            const dataTextAttr = a.text || a.description ? `data-text="${a.text || a.description}"` : '';
            return `
                <div class="active-ability-tag" ${cardIdAttr} ${dataTextAttr}>
                    ${Tooltips.enrichAbilityText(a.name || 'Ability')}
                </div>
            `;
        }).join('');
    },

    updateLogDifferential: (containerId = 'rule-log') => {
        const ruleLogEl = document.getElementById(containerId);
        if (!ruleLogEl) return;

        const state = State.data;
        const currentLang = State.currentLang;
        const showFriendlyAbilities = State.showFriendlyAbilities;

        const currentLogCount = (state.rule_log || []).length;
        const currentHistoryCount = (state.turn_history || []).length;

        if (currentLogCount < PerformanceMonitor._lastLogCount || currentHistoryCount < PerformanceMonitor._lastHistoryCount) {
            PerformanceMonitor._lastLogCount = currentLogCount;
            PerformanceMonitor._lastHistoryCount = currentHistoryCount;
            LogRenderer.renderRuleLog(containerId);
            return;
        }

        const newLogEntries = state.rule_log.slice(PerformanceMonitor._lastLogCount);
        const newHistoryEntries = (state.turn_history || []).slice(PerformanceMonitor._lastHistoryCount);

        if (newLogEntries.length === 0 && newHistoryEntries.length === 0) return;

        if (newHistoryEntries.length > 0) {
            const turnHistorySection = ruleLogEl.querySelector('.turn-history-section');
            if (turnHistorySection) {
                [...newHistoryEntries].reverse().forEach(event => {
                    const filteredEvent = LogFilter.applyFilters([event])[0];
                    if (filteredEvent) {
                        const entry = LogRenderer.createTurnEventElement(event);
                        turnHistorySection.insertBefore(entry, turnHistorySection.firstChild || null);
                    }
                });
            }
        }

        if (newLogEntries.length > 0) {
            const ruleLogSection = ruleLogEl.querySelector('.rule-log-section');
            if (ruleLogSection) {
                [...newLogEntries].reverse().forEach(entry => {
                    const div = LogRenderer.createStandaloneLogEntry(
                        { entry, body: entry.replace(/^\[Turn \d+\]\s*/, ''), turnPrefix: '' },
                        currentLang,
                        showFriendlyAbilities
                    );
                    ruleLogSection.insertBefore(div, ruleLogSection.firstChild || null);
                });
            }
        }

        PerformanceMonitor._lastLogCount = currentLogCount;
        PerformanceMonitor._lastHistoryCount = currentHistoryCount;

        if (!State.showingFullLog) ruleLogEl.scrollTop = 0;
    }
};

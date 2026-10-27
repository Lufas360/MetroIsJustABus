// Builds the Milestone 1 requirements document from docs/requirements.md.
// Run: (cd docs/deliverables && npm i --no-save docx && node build-m1.js)
const fs = require('fs')
const path = require('path')
const {
  Document, Packer, Paragraph, TextRun, Table, TableRow, TableCell, WidthType,
  ShadingType, BorderStyle, AlignmentType, HeadingLevel, LevelFormat, PageBreak,
  Header, Footer, PageNumber, TableOfContents, VerticalAlign,
} = require('docx')

const REPO = path.resolve(__dirname, '../..')
const OUT = path.join(REPO, 'docs/deliverables/MetroIsJustABus-M1-Requirements.docx')
const md = fs.readFileSync(path.join(REPO, 'docs/requirements.md'), 'utf8')

// ---------- markdown table parsing ----------
function tableAfter(heading) {
  const lines = md.split('\n')
  let i = lines.findIndex((l) => l.trim() === heading)
  if (i < 0) throw new Error(`Heading not found: ${heading}`)
  while (!lines[i].startsWith('|')) i++
  const rows = []
  for (; i < lines.length && lines[i].startsWith('|'); i++) {
    const cells = lines[i].split('|').slice(1, -1).map((c) => c.trim().replace(/`/g, ''))
    if (cells.every((c) => /^-+$/.test(c))) continue
    rows.push(cells)
  }
  return rows.slice(1) // drop header
}
const brief = tableAfter('## Brief-level requirements')
const isNfr = (r) => r[0].startsWith('NFR')
const isProc = (r) => r[0].startsWith('PROC')

// ---------- styling helpers ----------
const FONT = 'Calibri'
const ACCENT = '1F3864'
const HEAD_FILL = 'D9E2F3'
const PAGE_W = 11906, MARGIN = 1134, CONTENT_W = PAGE_W - 2 * MARGIN // A4, 2 cm margins
const border = { style: BorderStyle.SINGLE, size: 4, color: 'A6A6A6' }
const borders = { top: border, bottom: border, left: border, right: border }

const p = (text, opts = {}) =>
  new Paragraph({ spacing: { after: 120 }, ...opts, children: runs(text) })
// **bold** support inside plain strings
function runs(text, base = {}) {
  return text.split(/(\*\*[^*]+\*\*)/).filter(Boolean).map((part) =>
    part.startsWith('**')
      ? new TextRun({ text: part.slice(2, -2), bold: true, ...base })
      : new TextRun({ text: part, ...base }))
}
const h1 = (text) => new Paragraph({ heading: HeadingLevel.HEADING_1, children: [new TextRun(text)] })
const h2 = (text) => new Paragraph({ heading: HeadingLevel.HEADING_2, children: [new TextRun(text)] })
const bullet = (text) => new Paragraph({ numbering: { reference: 'bullets', level: 0 }, spacing: { after: 60 }, children: runs(text) })

function table(headers, rows, widths) {
  const scale = CONTENT_W / widths.reduce((a, b) => a + b, 0)
  const w = widths.map((x) => Math.floor(x * scale))
  w[w.length - 1] += CONTENT_W - w.reduce((a, b) => a + b, 0)
  const cell = (text, i, head) => new TableCell({
    borders,
    width: { size: w[i], type: WidthType.DXA },
    shading: head ? { fill: HEAD_FILL, type: ShadingType.CLEAR, color: 'auto' } : undefined,
    margins: { top: 60, bottom: 60, left: 100, right: 100 },
    verticalAlign: VerticalAlign.TOP,
    children: [new Paragraph({ children: runs(String(text), { size: 18, bold: head || undefined }) })],
  })
  return new Table({
    width: { size: CONTENT_W, type: WidthType.DXA },
    columnWidths: w,
    rows: [
      new TableRow({ tableHeader: true, children: headers.map((h, i) => cell(h, i, true)) }),
      ...rows.map((r) => new TableRow({ cantSplit: true, children: r.map((c, i) => cell(c, i, false)) })),
    ],
  })
}
const spacer = () => new Paragraph({ spacing: { after: 120 }, children: [] })
const reqTable = (rows) => [table(['ID', 'Requirement', 'Source', 'Verification'], rows, [1100, 4700, 1400, 2400]), spacer()]

// ---------- content ----------
const rationale = {
  'D-01': 'The brief requires delays to reach passengers but gives no source of real-time data. Simulated telemetry provides one, adds an independent component, and produces realistic failures (offline buses, duplicates) for testing and the demo.',
  'D-02': 'Three types cover the three validity models the brief mentions (p.7): a time-limited single journey, a multi-day period, and a recurring subscription.',
  'D-03': 'Exercises scheduled, asynchronous work and failure handling across the payment boundary. The grace period stops a passenger losing the pass to one transient failure.',
  'D-04': 'The brief does not mention payment, and a prototype must not handle real money. A separate mock makes purchase a multi-component operation that needs idempotency and reconciliation (p.8-9). JetStream gives durable streams with built-in deduplication; the outbox prevents losing events between a database commit and a publish.',
  'D-05': 'QR codes are the usual transit medium. The signature prevents forged tickets, and a separate validator device exercises validation through the API from another machine.',
  'D-06': 'Door counters match real buses and let occupancy decrease when people leave; validations alone only increase. Refusing boarding when full is unrealistic, so capacity is advisory. Passengers see a coarse level ("where appropriate", p.7).',
  'D-07': 'Automatic detection informs passengers quickly; operator override keeps humans in control and settles conflicts between the two sources.',
  'D-08': 'In-app notifications meet the brief with no external provider. Email would add a provider and harder duplicate-delivery handling.',
  'D-09': 'Offline validation needs conflict resolution when one single-use ticket is used on two offline devices, which is out of proportion to the timeline. The failure behaviour is made explicit instead.',
  'D-10': 'Real data makes the system and demo credible and fixes the geography. The network is small enough (5 lines, about 42 stations) to model completely.',
  'D-11': 'No external identity dependency. Device keys separate machine identities from people.',
  'D-13': 'Keeps the model simple (no schedule versions) while past delays stay meaningful because each delay stores the time it was compared with. Small, valuable operational events are kept; high-volume GPS pings are not. Auditing staff and security events gives accountability without duplicating passenger records already kept in orders and tickets.',
  'D-14': 'The brief only says validations "may" affect occupancy (p.7). Door sensors count everyone who boards, including passengers without a valid ticket, so they measure occupancy directly. Keeping ticketing out avoids double counting and coupling, so a failure in one cannot corrupt the other.',
  'D-15': 'OpenStreetMap and the official PDFs are openly available and need no operator data feed. Labelling the denser demo timetable as derived keeps it distinct from the official one, and recording source, date and licence keeps the data traceable (A-01).',
  'D-16': 'Capacity is the manufacturer figure, so it is configurable rather than a verified legal limit. Coarse thresholds suit passengers; clamping the label and flagging out-of-range counts keeps a faulty sensor from showing a nonsense level.',
  'D-17': 'Prices are invented for the prototype (A-03). Cents avoid rounding errors, and one flat price per type keeps the model simple.',
  'D-18': 'Testable targets are needed to verify NFR-03 and the telemetry flow. They are illustrative, sized to the demo (100 passengers, 35 buses), and the team set recovery time instead of an availability percentage.',
  'D-12': 'Keeps the number of deployables manageable for five people while keeping the independent boundaries the brief requires (p.8).',
}

const ambiguities = [
  ['AMB-01', 'Missing', 'Ticket types, prices and validity rules are not given; only that types "may differ in price, period of validity, conditions of use, or number of permitted journeys" (p.7).', 'D-02, FR-18. D-17, FR-18: illustrative prices (A-03).'],
  ['AMB-02', 'Missing', 'How tickets are paid for is not mentioned.', 'D-04, FR-19..21.'],
  ['AMB-03', 'Ambiguity', 'Validity "may depend on ... previous validations" (p.7): transfers and repeated scans are undefined.', 'FR-18 (60 min with transfers), FR-26.'],
  ['AMB-04', 'Missing', 'Trips may be delayed or disrupted (p.7), but the brief does not say how the system learns about it.', 'D-01, D-07, FR-10, FR-14.'],
  ['AMB-05', 'Ambiguity', '"Passenger activity, including ticket validations, may affect the occupancy" (p.7): the signal, how occupancy decreases, and whether capacity is enforced are unspecified.', 'D-06, D-14: occupancy only from door sensors; validations never affect it (FR-11, FR-30).'],
  ['AMB-06', 'Ambiguity', 'Capacity visible to passengers "where appropriate" (p.7).', 'D-06, FR-29.'],
  ['AMB-07', 'Missing', 'Notification channels, delivery latency and history are unspecified.', 'D-08, FR-33. Latency and load targets in NFR-12 (D-18).'],
  ['AMB-08', 'Missing', 'Authentication and authorization of passengers, staff and devices are not described.', 'D-11, FR-42, FR-43.'],
  ['AMB-09', 'Ambiguity', 'Schedules vary by "day of the week or other operational conditions" (p.7).', 'FR-01.4 (day types). Other conditions are modelled as disruptions (assumption).'],
  ['AMB-10', 'Ambiguity', '"Historical information may be relevant" (p.8): which information and for how long.', 'D-13, FR-41, FR-44..46, A-05.'],
  ['AMB-11', 'Ambiguity', 'Precedence between overlapping or conflicting disruptions.', 'FR-14 (operator overrides telemetry). Overlaps open.'],
  ['AMB-12', 'Missing', 'No network data (lines, stops, schedules) is provided.', 'D-10, D-15, FR-01.1/2/5.'],
  ['AMB-13', 'Missing', 'No performance, availability or load targets.', 'D-18, NFR-12, NFR-13.'],
  ['AMB-14', 'Inconsistency', 'A "core backend responsible for the main functionality" is required, yet "a single backend ... through a REST API does not satisfy" the requirement (p.8); the core boundary is unclear.', 'NFR-08, D-12, ADR 0002. NATS plus outbox accepted as assumption A-06.'],
  ['AMB-15', 'Inconsistency', 'The project constitution treats trip capacity as an invariant under concurrency, while D-06 makes capacity advisory.', 'Constitution amended to v1.1.0 (D-14): occupancy comes only from door sensors, is independent of ticketing, and capacity is advisory.'],
  ['AMB-16', 'Ambiguity', 'Validation behaviour when components are unavailable, given "without ... recording the same validation" twice (p.8).', 'D-09, FR-25, FR-26.'],
  ['AMB-17', 'Missing', 'Time zone and time handling are not mentioned, though validity depends on time.', 'NFR-11, A-02.'],
]

const components = [
  ['passenger-web', 'React + Vite + TypeScript app served by nginx: passenger map, tickets, subscriptions, validator page and admin pages; proxies /api.', 'FR-01.3, FR-15, FR-24, FR-28, FR-29, FR-36..39'],
  ['core-api', 'Network, schedules, disruptions, accounts, orders, tickets, validations and occupancy. Owns the core database and the outbox; consumes telemetry.', 'FR-01..05, FR-08, FR-10, FR-14, FR-18..31, FR-36..43'],
  ['notifications', 'Subscriptions, matching core events to subscribers, in-app inbox and real-time delivery. Owns its own database.', 'FR-06, FR-07, FR-32..35'],
  ['telemetry-gateway', 'Authenticates buses, validates telemetry and publishes it with deduplication ids.', 'FR-09, FR-11..13, FR-17'],
  ['bus-simulator', 'Simulated buses following route shapes and schedules; fault-injection control API.', 'FR-16'],
  ['payment-mock', 'Virtual, idempotent charges with test cards for each outcome.', 'FR-19..22'],
  ['PostgreSQL', 'One database per owning service (core, notifications).', 'NFR-07'],
  ['NATS JetStream', 'Durable event streams for telemetry and core domain events.', 'NFR-09'],
]

const flows = [
  ['Browser', 'passenger-web -> core-api / notifications', 'HTTP/JSON (sync)', 'User requests need an immediate answer.'],
  ['bus-simulator', 'telemetry-gateway', 'HTTP/JSON + device key', 'Mirrors a real vehicle uplink; retries reuse the sequence number.'],
  ['telemetry-gateway', 'core-api (and later notifications)', 'JetStream events', 'High-volume stream; decouples ingestion from processing.'],
  ['core-api', 'notifications', 'JetStream events via outbox', 'No lost events and no coupling to subscribers; notification outage does not affect core.'],
  ['core-api', 'payment-mock', 'HTTP/JSON with idempotency key and timeout', 'Payment result is needed to complete the order.'],
  ['passenger-web', 'notifications', 'Server-Sent Events', 'Real-time in-app delivery (FR-33).'],
]

const trace = [
  ['Lines as ordered stop sequences; schedules and trips (p.7)', 'FR-01, FR-01.1..5, FR-36', 'core-api, passenger-web'],
  ['Passenger information considers known changes (p.7)', 'FR-02, FR-15', 'core-api, passenger-web'],
  ['Delays, cancellations, diversions affecting lines, stops, trips or periods (p.7)', 'FR-02, FR-10, FR-14, FR-37', 'core-api, telemetry-gateway'],
  ['Ticket types; acquire and consult tickets (p.7)', 'FR-03, FR-18..22', 'core-api, payment-mock'],
  ['Validation, validity rules, recording validations (p.7)', 'FR-04, FR-23..28', 'core-api, passenger-web'],
  ['Staff information on ticket usage and validation (p.7)', 'FR-31, FR-39', 'core-api, passenger-web'],
  ['Trip occupancy and capacity (p.7)', 'FR-05, FR-11, FR-29..31, FR-47', 'telemetry-gateway, core-api'],
  ['Accounts, subscriptions, notifying affected passengers, preferences (p.7)', 'FR-06, FR-07, FR-32..35, FR-42', 'notifications, core-api'],
  ['Staff maintain network, tickets and disruptions; changes notify (p.7)', 'FR-08, FR-34, FR-36..38, FR-40', 'core-api, notifications'],
  ['Information lifecycles and history (p.7-8)', 'FR-41, FR-44..46', 'core-api, passenger-web'],
  ['Partial failures must not stop unrelated functionality (p.8)', 'NFR-03, NFR-10', 'all'],
  ['No duplicate tickets, validations or notifications (p.8)', 'FR-12, FR-19, FR-26, FR-35', 'core-api, notifications, telemetry-gateway'],
  ['Distributed architecture minimum (p.8)', 'NFR-01, NFR-08', 'all'],
  ['Sync and async communication, contracts, failures, consistency (p.8-9)', 'NFR-02, NFR-03, NFR-09', 'all'],
  ['Testing and verification (p.9)', 'NFR-04', 'pipeline'],
  ['CI/CDE/CD pipeline (p.9)', 'NFR-05', 'pipeline'],
  ['Deployment and infrastructure (p.9-10)', 'NFR-06, NFR-07', 'infrastructure'],
  ['AI-assisted and agentic engineering (p.1-6, 10)', 'PROC-01', 'process'],
]

const interventions = [
  ['30-day pass with no automatic renewal', 'Auto-renewing monthly pass with retries and a grace period (D-03).'],
  ['In-app and email notifications', 'In-app only (D-08).'],
  ['A few real SMTUC city-bus lines as seed data', 'The actual Coimbra Metrobus network, all 5 lines, with an accurate map (D-10).'],
  ['Messaging choice presented as options', 'Team asked for an explanation of NATS JetStream before choosing NATS + outbox (D-04).'],
  ['All open questions asked at once', 'Team asked for one question at a time; the agent switched to a step-by-step interview.'],
  ['Frontend stack as an open choice', 'React/Vite/TypeScript frontend, with the team\'s earlier decision to use Rust for the backend kept.'],
  ['Open-question answers kept as proposals', 'Team approved Q1-Q4 as decisions D-15..D-18 and Q5 as assumption A-06.'],
]

const milestoneMap = [
  ['Main functional and non-functional requirements', 'Sections 3, 4, 5'],
  ['Ambiguities, inconsistencies, missing information and assumptions', 'Sections 6, 8'],
  ['Traceability to the project description', 'Source columns; Section 10'],
  ['Initial decomposition into components and responsibilities', 'Section 9'],
  ['Evidence of LLM/AI use in requirements analysis', 'Section 11'],
  ['Justification of requirements and main decisions', 'Section 7'],
]

const refined = [
  ['3.2 Network and map', '### Network and map (refines FR-01)'],
  ['3.3 Bus telemetry', '### Bus telemetry (refines FR-02, FR-05)'],
  ['3.4 Tickets, payment and validation', '### Tickets, payment and validation (refines FR-03, FR-04)'],
  ['3.5 Occupancy', '### Occupancy (refines FR-05)'],
  ['3.6 Notifications', '### Notifications (refines FR-06, FR-07)'],
  ['3.7 Operational staff', '### Operational staff / admin (refines FR-08)'],
  ['3.8 Accounts and security', '### Accounts and security (refines FR-06)'],
]

const assumptions = md.split('## Assumptions')[1].split('## Scope')[0]
  .split(/\n- /).map((s) => s.replace(/\s+/g, ' ').trim()).filter((s) => s.startsWith('A-'))
const scope = md.split('## Scope')[1].split('## Open questions')[0]
  .split(/\n- /).map((s) => s.replace(/\s+/g, ' ').trim()).filter(Boolean)

// ---------- document ----------
const cover = [
  new Paragraph({ spacing: { before: 2400, after: 200 }, children: [new TextRun({ text: 'MetroIsJustABus', size: 56, bold: true, color: ACCENT })] }),
  new Paragraph({ spacing: { after: 600 }, children: [new TextRun({ text: 'Requirements Specification', size: 36, color: ACCENT })] }),
  p('Automated Software Engineering 2026/2027 · Course Project'),
  p('Milestone 1: Requirements · delivery 27 October 2026'),
  p('Version 1.2 · 27 October 2026 · Open questions resolved (D-15..D-18)'),
  new Paragraph({ spacing: { before: 600, after: 120 }, children: [new TextRun({ text: 'Team', bold: true })] }),
  table(['Name', 'Student number'], [
    ['Luís Filipe Lopes Henriques', '2021226162'],
    ['Miguel Cabeleira dos Santos', '2024129272'],
    ['Ivo Leonardo Almeida Freire', '2022257546'],
    ['Simão Cavaleiro', '20232215'],
    ['André Ramos', '2023227306'],
  ], [5600, 4000]),
  new Paragraph({ children: [new PageBreak()] }),
  new Paragraph({ spacing: { after: 200 }, children: [new TextRun({ text: 'Contents', size: 32, bold: true, color: ACCENT })] }),
  new TableOfContents('Contents', { hyperlink: true, headingStyleRange: '1-2' }),
  new Paragraph({ children: [new PageBreak()] }),
]

const body = [
  h1('1. Introduction'),
  h2('1.1 Purpose'),
  p('This document specifies the requirements of MetroIsJustABus, a distributed system for an urban bus network and its passenger services. It is the Milestone 1 deliverable. The table below shows where each Milestone 1 criterion is addressed.', { keepNext: true }),
  table(['Milestone 1 criterion', 'Where'], milestoneMap, [6400, 3200]), spacer(),
  h2('1.2 Sources'),
  bullet('**Project brief:** Automated_Software_Development_Project_Complete.v1.0.pdf, version 1.0 (29 September 2026). Cited as "Brief p.N" or "(p.N)".'),
  bullet('**Team decisions:** requirements session of 16 October 2026, recorded as D-01..D-14; D-15..D-18 from Miguel Santos\'s answers of 19 October 2026, approved by the team on 27 October 2026 (Section 7).'),
  bullet('**Public information** on the Coimbra Metrobus (Sistema de Mobilidade do Mondego, operated by Metro Mondego), used for the network model.'),
  bullet('**Repository:** docs/requirements.md is the document made by the team that served as the source of truth; this document is generated from it.'),
  h2('1.3 Conventions'),
  bullet('Every requirement is stated as "MetroIsJustABus shall ...".'),
  bullet('**FR / NFR / PROC:** functional, non-functional and process requirements. FR-01..08 and NFR-01..07 restate the brief; higher numbers and dotted IDs (FR-01.1) refine them.'),
  bullet('**D-NN** decisions, **A-NN** assumptions, **AMB-NN** ambiguities and gaps found in the brief.'),
  bullet('**Source** names the brief page or decision a requirement comes from; **Verification** names how it will be checked.'),

  h1('2. System overview'),
  h2('2.1 Context'),
  p('MetroIsJustABus models the Coimbra Metrobus: lines made of ordered stops, schedules with planned trips, and disruptions that change normal operation. Passengers browse the network, follow buses live on a map, buy virtual tickets shown as QR codes, validate them on board, and receive notifications about what they subscribed to. Operational staff maintain the network, tickets and disruptions and monitor operation. Simulated buses report their position, stop events and passenger counts, so the system has real-time data to work with.'),
  h2('2.2 Stakeholders and actors'),
  table(['Actor', 'Role'], [
    ['Passenger', 'Browses network and live buses, buys and uses tickets, manages subscriptions.'],
    ['Operator (staff)', 'Maintains network, schedules and disruptions; monitors fleet, occupancy and validations.'],
    ['Administrator (staff)', 'Everything an operator can do, plus ticket types and prices, staff accounts and devices.'],
    ['Bus (device)', 'Simulated vehicle reporting telemetry through an authenticated API.'],
    ['Validator (device)', 'On-board device that scans ticket QR codes and asks the system to validate them.'],
    ['Teaching staff', 'Evaluate process, AI-usage evidence, pipeline and deployment (process requirements).'],
  ], [2400, 7200]), spacer(),
  h2('2.3 Scope and priorities'),
  ...scope.map(bullet),

  h1('3. Functional requirements'),
  h2('3.1 Requirements from the brief'),
  ...reqTable(brief.filter((r) => !isNfr(r) && !isProc(r))),
  ...refined.flatMap(([title, heading]) => [h2(title), ...reqTable(tableAfter(heading))]),

  h1('4. Non-functional requirements'),
  h2('4.1 Requirements from the brief'),
  ...reqTable(brief.filter(isNfr)),
  h2('4.2 Architecture and operation'),
  ...reqTable(tableAfter('### Architecture (refines NFR-01, NFR-02)')),

  h1('5. Process requirements'),
  ...reqTable(brief.filter(isProc)),
  p('PROC-01 applies to every activity, including this requirements work (Section 11).'),

  h1('6. Ambiguities, inconsistencies and missing information'),
  p('Found by analysing the brief section by section. Each is resolved by a decision, requirement or assumption, or is recorded as an assumption pending review (Section 8).', { keepNext: true }),
  table(['ID', 'Type', 'Finding', 'Resolution'], ambiguities, [950, 1250, 4500, 2900]), spacer(),

  h1('7. Decisions and rationale'),
  table(['ID', 'Decision', 'Affects', 'Rationale'],
    tableAfter('## Decisions log').map(([id, d, a]) => [id, d, a, rationale[id]]),
    [750, 2700, 1500, 4650]), spacer(),

  h1('8. Assumptions'),
  ...assumptions.map(bullet),
  p('**Confirmation:** A-06 (NATS JetStream with the outbox) was confirmed by Miguel Santos on 27 October 2026. No separate confirmation from the teaching staff is recorded.'),

  h1('9. Initial component decomposition'),
  h2('9.1 Components and responsibilities'),
  table(['Component', 'Responsibility', 'Main requirements'], components, [1900, 5000, 2700]), spacer(),
  h2('9.2 Communication'),
  table(['From', 'To', 'Mechanism', 'Why'], flows, [1700, 2600, 2300, 3000]), spacer(),
  h2('9.3 Consistency and failure handling'),
  bullet('Each service owns its data; no service reads another service\'s database.'),
  bullet('Core domain events are written to an outbox in the same transaction as the change and relayed to JetStream; event ids double as deduplication ids, and consumers keep an inbox of processed ids. This gives at-least-once delivery with idempotent effects.'),
  bullet('Retriable operations (purchase, validation, telemetry) carry idempotency keys or sequence numbers.'),
  bullet('Services start without their dependencies, report readiness separately from liveness, and reconnect on their own. Core keeps serving the network and validating issued tickets while notifications, telemetry or payment are down (NFR-10).'),
  p('The full rationale is in ADR 0002 (docs/adr/0002-components-and-messaging.md).'),

  h1('10. Traceability matrix'),
  p('Each statement of the brief maps to the requirements that implement it and the components responsible. Refined requirements trace back through their parent IDs and the Source column.', { keepNext: true }),
  table(['Brief statement', 'Requirements', 'Components'], trace, [4400, 2700, 2500]), spacer(),

  h1('11. Use of AI in requirements engineering'),
  h2('11.1 Tools and tasks'),
  bullet('**6 October 2026, Codex (model not recorded):** read all ten pages of the brief and produced the first inventory (FR-01..08, NFR-01..07, PROC-01) with a list of questions needing decisions.'),
  bullet('**16 October 2026, Claude Code (Claude Opus 5.5):** read the brief and the repository, proposed the telemetry, ticketing, payment and admin design, and listed missing items. It then interviewed the team one decision at a time, checked public facts about the Metrobus network, wrote docs/requirements.md and ADR 0002, and generated this document from them.'),
  bullet('**24 and 27 October 2026, Claude Code (Claude Sonnet 5.5):** wrote the team\'s answers to the open questions into the requirements as D-15..D-18, FR-01.5, FR-47, NFR-12, NFR-13 and A-06, and regenerated this document.'),
  h2('11.2 Human intervention'),
  p('The agent proposed; the team decided. Where the team departed from the agent\'s recommendation:', { keepNext: true }),
  table(['Agent proposal', 'Team decision'], interventions, [4300, 5300]), spacer(),
  h2('11.3 Validation'),
  bullet('Every requirement cites a brief page or a recorded decision (Source column); the traceability matrix covers every section of the technical description.'),
  bullet('Facts the agent introduced from outside the brief (Metrobus lines and stations) were checked against public sources and recorded as assumption A-01, because the network is still changing.'),
  bullet('Requirements were checked against the Milestone 1 criteria (Section 1.1).'),
  h2('11.4 Observations'),
  bullet('The agent was effective at systematic gap-finding in the brief and at turning decisions into consistent, numbered requirements.'),
  bullet('It needed human input for domain context (the real Metrobus network), team preferences and what the evaluators expect.'),
  bullet('A one-question-at-a-time interview worked better for the team than a single long list of questions.'),
  p('Evidence: docs/evidence/ai-log.csv, entries of 6, 16, 24 and 27 October 2026.'),
]

const doc = new Document({
  creator: 'MetroIsJustABus team',
  title: 'MetroIsJustABus Requirements Specification',
  description: 'Milestone 1 requirements',
  features: { updateFields: true },
  styles: {
    default: { document: { run: { font: FONT, size: 21 } } },
    paragraphStyles: [
      { id: 'Heading1', name: 'Heading 1', basedOn: 'Normal', next: 'Normal', quickFormat: true,
        run: { size: 32, bold: true, font: FONT, color: ACCENT },
        paragraph: { spacing: { before: 360, after: 160 }, outlineLevel: 0, keepNext: true } },
      { id: 'Heading2', name: 'Heading 2', basedOn: 'Normal', next: 'Normal', quickFormat: true,
        run: { size: 25, bold: true, font: FONT, color: ACCENT },
        paragraph: { spacing: { before: 240, after: 120 }, outlineLevel: 1, keepNext: true } },
    ],
  },
  numbering: {
    config: [{ reference: 'bullets', levels: [{ level: 0, format: LevelFormat.BULLET, text: '•', alignment: AlignmentType.LEFT,
      style: { paragraph: { indent: { left: 540, hanging: 270 } } } }] }],
  },
  sections: [{
    properties: { page: { size: { width: PAGE_W, height: 16838 }, margin: { top: MARGIN, bottom: MARGIN, left: MARGIN, right: MARGIN } } },
    headers: { default: new Header({ children: [new Paragraph({ alignment: AlignmentType.RIGHT,
      children: [new TextRun({ text: 'MetroIsJustABus · Requirements Specification · Milestone 1', size: 16, color: '808080' })] })] }) },
    footers: { default: new Footer({ children: [new Paragraph({ alignment: AlignmentType.CENTER,
      children: [new TextRun({ children: [PageNumber.CURRENT, ' / ', PageNumber.TOTAL_PAGES], size: 16, color: '808080' })] })] }) },
    children: [...cover, ...body],
  }],
})

fs.mkdirSync(path.dirname(OUT), { recursive: true })
Packer.toBuffer(doc).then((buf) => {
  fs.writeFileSync(OUT, buf)
  console.log(`Wrote ${OUT} (${buf.length} bytes); assumptions=${assumptions.length} scope=${scope.length}`)
})

// Member report. Every piece of text comes from the data file. Strings loaded
// with json() are always plain text, never markup, so names with #, _, @ or *
// render literally.
#let m = json(sys.inputs.at("data", default: "data.json"))

#let muted = luma(95)
#let rule = luma(205)

#let ordinal(n) = {
  let suffix = if calc.rem(n, 100) in (11, 12, 13) { "th" } else {
    ("th", "st", "nd", "rd").at(calc.rem(n, 10), default: "th")
  }
  str(n) + suffix
}

#let date(iso) = {
  let (year, month, day) = iso.split("-").map(int)
  datetime(year: year, month: month, day: day).display("[month repr:short] [day padding:none], [year]")
}

// "2026-11-16T22:45:03Z" -> "Nov 16, 2026 22:45 UTC"
#let stamp(iso) = date(iso.slice(0, 10)) + " " + iso.slice(11, 16) + " UTC"

#let thousands(n) = {
  let digits = str(n)
  let out = ""
  for (i, digit) in digits.clusters().enumerate() {
    if i > 0 and calc.rem(digits.len() - i, 3) == 0 { out += "," }
    out += digit
  }
  out
}

#let years(s) = str(s.start_year) + "–" + (if s.end_year == none { "present" } else { str(s.end_year) })

#let congresses(s) = {
  if s.first_congress == none { [] } else if s.first_congress == s.last_congress {
    ordinal(s.first_congress)
  } else {
    ordinal(s.first_congress) + "–" + ordinal(s.last_congress)
  }
}

#let facts(rows) = grid(
  columns: (7em, 1fr),
  column-gutter: 1em,
  row-gutter: 0.7em,
  ..rows.map(((label, value)) => (text(fill: muted, label), value)).flatten(),
)

#let note(body) = text(9pt, fill: muted, body)

#set document(title: m.name + " — Member report")
#set page(
  paper: "us-letter",
  margin: (x: 0.85in, top: 0.8in, bottom: 0.9in),
  footer: context {
    set text(8pt, fill: muted)
    [Data retrieved #date(m.as_of) from api.congress.gov · generated #stamp(m.generated_at)]
    h(1fr)
    counter(page).display("1 of 1", both: true)
  },
)
#set text(font: "Libertinus Serif", size: 10.5pt, lang: "en")
#set table.cell(breakable: false)
#show heading.where(level: 2): it => block(
  above: 1.6em,
  below: 0.8em,
  width: 100%,
  inset: (bottom: 4pt),
  stroke: (bottom: 0.5pt + rule),
  text(12.5pt, weight: "bold", it.body),
)

// Header
#let tag = (if m.party_code != none { m.party_code } else { m.party.first() }) + "-" + m.state_code
#let place = m.state_name + (if m.seat != none { ", " + m.seat } else { "" })

#block(below: 1.4em)[
  #text(22pt, weight: "bold", m.name)
  #h(0.3em)
  #text(14pt, fill: muted, "(" + tag + ")")
  #if not m.is_current {
    h(0.5em)
    box(
      baseline: 15%,
      inset: (x: 5pt, y: 3pt),
      radius: 2pt,
      stroke: 0.6pt + muted,
      text(8pt, weight: "bold", tracking: 0.6pt, fill: muted, upper("Former member")),
    )
  }
  #v(0.2em)
  #text(12pt, (m.role, place, m.party).join(" · "))
  #linebreak()
  #note("Bioguide ID " + m.bioguide_id)
]

== Contact

#let contact = (
  ("Website", if m.official_url != none { link(m.official_url) }),
  ("Office", m.office_address),
  ("Phone", m.phone),
).filter(((_, value)) => value != none)

#if contact.len() == 0 {
  note("No current contact information.")
} else {
  facts(contact)
}

== Service

#table(
  columns: (auto, auto, 1fr),
  stroke: none,
  inset: (x: 0pt, y: 4pt),
  column-gutter: 2.5em,
  table.header(..("Chamber", "Years", "Congresses").map(h => text(fill: muted, h))),
  ..m.service.map(s => (s.chamber, years(s), congresses(s))).flatten(),
)

== Legislation

#let counts = (
  ("Sponsored", m.sponsored_count),
  ("Cosponsored", m.cosponsored_count),
).filter(((_, count)) => count != none)

#if counts.len() == 0 {
  note("No legislation counts available.")
} else {
  facts(counts.map(((label, count)) => (label, thousands(count))))
  v(0.6em)
  note("Counts include bills, resolutions, and amendments.")
}

== Recent sponsored bills

#let bill-id(b) = stack(
  spacing: 0.5em,
  strong(b.citation),
  note(ordinal(b.congress) + " Congress"),
  note("Introduced " + date(b.introduced)),
)

#let bill-detail(b) = {
  let action = if b.latest_action_text != none {
    let when = if b.latest_action_date != none { ", " + date(b.latest_action_date) } else { "" }
    text(9.5pt)[#text(fill: muted)[Latest action#when:] #b.latest_action_text]
  }
  stack(
    spacing: 0.55em,
    ..(
      if b.title != none { b.title } else { text(fill: muted, "Untitled") },
      if b.policy_area != none { note(emph(b.policy_area)) },
      action,
    ).filter(item => item != none),
  )
}

#if m.recent_sponsored.len() == 0 {
  note("No sponsored bills found.")
} else {
  note("The " + str(m.recent_sponsored.len()) + " most recently introduced bills and resolutions, newest first.")
  table(
    columns: (1.3in, 1fr),
    column-gutter: 1.2em,
    inset: (x: 0pt, y: 8pt),
    stroke: (_, y) => if y > 0 { (top: 0.5pt + rule) },
    ..m.recent_sponsored.map(b => (bill-id(b), bill-detail(b))).flatten(),
  )
}

+++
title = "fieldlink"
description = "Hand contracted field work to the firms you trust. Every job can say who was allowed to do it, how we know it was done, and what is owed for it."
template = "index.html"

[extra]
is_home = true

# Shown on the page and as its FAQPage data.
[[extra.faq]]
q = "What is fieldlink?"
a = "Open-source software for utilities and metering operators in Germany that have field work, such as meter exchanges, done by contracted craft firms. It decides whether a firm and its fitter may do a job, checks the evidence of the visit and states what is owed for it."

[[extra.faq]]
q = "How do jobs get in?"
a = "As a spreadsheet (CSV or XLSX), as JSON over REST, or as a work request from an asset register in the TMF697 profile work-request@1. All are checked by the same rules, and every fault is named with its field."

[[extra.faq]]
q = "Can an asset register order meter exchanges and get the result back?"
a = "Yes. One request is one visit with up to 20 devices. A signed event tells the register what became of each, with the new device's plate, the readings, the state of the seals and the photos' digests."

[[extra.faq]]
q = "How is the appointment with the household made?"
a = "As each job type says: none for deadline-only work, a day the firm agrees, a day announced in writing two weeks ahead with an Ersatztermin (MsbG § 38), or a window the Auftraggeber books itself, as a telecom provider does (TKG § 58). The household sees its day on a page without personal data and can wish for another."

[[extra.faq]]
q = "Does a craft firm need an account or an app?"
a = "No. The firm takes a package and assigns its jobs from a link, and the fitter does the visit in the phone's browser. After the start it works without a connection."

[[extra.faq]]
q = "Is it accessible, and can it be used by keyboard alone?"
a = "Yes. Every screen is checked against WCAG 2.2 AA in light, dark and more contrast. Every action has a key, ⌘K or Ctrl K finds any area or command, and a reversible action offers „Rückgängig“ instead of asking first. The screens are in German and English."

[[extra.faq]]
q = "How is a finished job proven?"
a = "Each job exports as a signed bundle with its photos, its readings and the three answers. Anyone can verify it offline, with the command line or a single HTML page."

[[extra.faq]]
q = "What does it take to run it?"
a = "One container image, native on amd64 and arm64, and PostgreSQL. It is free under MIT or Apache-2.0, and the crates it is made of can be used in a service of your own."

[[extra.faq]]
q = "Can a deployment's files be checked before it starts?"
a = "Yes. fieldlinkd check reads the catalogue and the data directory as a start would and names every fault by file and line, without a database. A generated sites.csv is checked on its own with fieldlinkd check --sites."
+++

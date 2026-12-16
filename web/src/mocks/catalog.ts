// The sample catalogue's sources as Einsatz reads them for a job's version. A
// test holds these texts equal to the files under catalog/example-msb.
import type { Schemas } from "../api/lite";

export const CATALOG_FILES: { path: string; text: string }[] = [
  {
    path: "catalog.toml",
    text: `[catalogue]
name = "Beispielkatalog Messstellenbetrieb"

[nachweis.handwerksrolle]
subject = "firm"
label   = "Eintrag in der Handwerksrolle"
scopes  = ["elektrotechniker", "installateur-heizungsbauer"]
rule    = "DE-HwO-1-1"

[nachweis.installateurverzeichnis]
subject = "firm"
label   = "Eintrag im Installateurverzeichnis"
rule    = "DE-NAV-13-2"

[nachweis.elektrofachkraft]
subject = "person"
label   = "Elektrofachkraft (Erklärung des Arbeitgebers)"
scopes  = ["niederspannung"]
rule    = "DE-DGUV-V3-3"

[check.sharp]
threshold = 100
`,
  },
  {
    path: "jobs/zaehlerwechsel.toml",
    text: `name      = "Zählerwechsel Strom"
result    = "device-change.v1"
attempts  = 2
prices    = ["done", "wasted-trip"]
retention = "messgeraet-5"

[price_for]
accepted     = "done"
failed-visit = "wasted-trip"

[[requires.firm]]
nachweis = "handwerksrolle"
scope    = "elektrotechniker"

[[requires.firm]]
nachweis = "installateurverzeichnis"

[[requires.person]]
nachweis = "elektrofachkraft"
scope    = "niederspannung"

[[step]]
id    = "old-meter"
label = "Alten Zähler ablesen"

  [[step.capture]]
  id     = "old-serial"
  kind   = "scan"
  label  = "Zählernummer scannen"
  expect = "device.serial"
  fills  = "old.serial"

  [[step.capture]]
  id    = "old-reading"
  kind  = "reading"
  label = "Zählerstand"
  per   = "register"
  fills = "old.readings"

  [[step.capture]]
  id     = "old-photo"
  kind   = "photo"
  label  = "Foto des alten Zählers"
  checks = ["sharp"]
  fills  = "old.photo"

[[step]]
id    = "new-meter"
label = "Neuen Zähler einbauen"

  [[step.capture]]
  id    = "new-serial"
  kind  = "scan"
  label = "Zählernummer scannen"
  fills = "new.serial"

  [[step.capture]]
  id    = "new-reading"
  kind  = "reading"
  label = "Zählerstand"
  per   = "register"
  fills = "new.readings"

  [[step.capture]]
  id     = "new-photo"
  kind   = "photo"
  label  = "Foto des neuen Zählers"
  checks = ["sharp"]
  fills  = "new.photo"

  [[step.capture]]
  id      = "marks"
  kind    = "choice"
  label   = "Eichmarken und Plomben"
  fills   = "seals"
  options = [
    { id = "intact",  label = "unversehrt" },
    { id = "damaged", label = "beschädigt" },
  ]

[appointment]
policy    = "notice"                    # none | agreed | notice
lead_days = 14                          # notice only, 14–90: two weeks at least (MsbG § 38)

[[register]]
code = "1.8.0"
unit = "kWh"
`,
  },
];

type Step = Schemas["Step"];

/** The steps the sources above compile to, as the service serialises them. */
export const STEPS: Step[] = [
  {
    id: "old-meter",
    label: "Alten Zähler ablesen",
    captures: [
      { id: "old-serial", label: "Zählernummer scannen", kind: "scan", expect: "device.serial" },
      { id: "old-reading", label: "Zählerstand", kind: "reading", per: "register" },
      { id: "old-photo", label: "Foto des alten Zählers", kind: "photo", checks: ["sharp"] },
    ],
  },
  {
    id: "new-meter",
    label: "Neuen Zähler einbauen",
    captures: [
      { id: "new-serial", label: "Zählernummer scannen", kind: "scan", expect: null },
      { id: "new-reading", label: "Zählerstand", kind: "reading", per: "register" },
      { id: "new-photo", label: "Foto des neuen Zählers", kind: "photo", checks: ["sharp"] },
      {
        id: "marks",
        label: "Eichmarken und Plomben",
        kind: "choice",
        options: [
          { id: "intact", label: "unversehrt" },
          { id: "damaged", label: "beschädigt" },
        ],
      },
    ],
  },
];

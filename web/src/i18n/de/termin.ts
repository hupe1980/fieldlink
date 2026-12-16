// The household's appointment page. Customer text follows the Auftraggeber's
// `anrede`: both forms are written out, German does not turn one into the other.
export const terminSie = {
  termin: {
    document: "Ihr Termin",
    from: "Eine Nachricht von {name}",
    agreedLead: "Ihr Termin für {work}",
    whole: "Die Uhrzeit spricht die Firma mit Ihnen ab.", // anrede: sie
    morning: "vormittags",
    afternoon: "nachmittags",
    window: "{from} bis {until} Uhr",
    firm: "Es kommt jemand von {firm}.",
    home: "Bitte seien Sie da, oder sorgen Sie dafür, dass jemand öffnet.", // anrede: sie
    calendar: "In den Kalender",
    announced: "Der Termin wurde Ihnen schriftlich angekündigt.", // anrede: sie
    byClient: "{name} hat diesen Termin mit Ihnen vereinbart.", // anrede: sie
    altTitle: "Ersatztermin",
    altLead: "Statt des angekündigten Tags können Sie diesen Termin nehmen:", // anrede: sie
    altUntil: "Wählbar bis {date}, solange er frei ist.",
    altTake: "Ersatztermin nehmen",
    altTaken: "Sie haben den Ersatztermin genommen.", // anrede: sie
    altGone: "Der Ersatztermin am {date} ist nicht mehr frei. Der angekündigte Tag bleibt.",
    altMoved: "Ihr Termin ist jetzt am {date}.",
    noneLead: "Noch kein Termin für {work}",
    noneFirm: "{firm} meldet sich bei Ihnen und vereinbart einen Tag.", // anrede: sie
    noneNoFirm: "Eine Firma meldet sich bei Ihnen und vereinbart einen Tag.", // anrede: sie
    noneClient: "{name} meldet sich bei Ihnen und vereinbart einen Termin.", // anrede: sie
    period: "Die Arbeit ist zwischen {first} und {last} geplant.",
    periodUntil: "Die Arbeit ist bis {last} geplant.",
    done: "Die Arbeit ist erledigt. Vielen Dank!",
    cancelled: "Der Auftrag wurde abgesagt. Es kommt niemand.",
    failed: "Die Arbeit konnte nicht erledigt werden. {name} meldet sich bei Ihnen.", // anrede: sie
    wishTitle: "Passt Ihnen der Tag nicht?", // anrede: sie
    wishTitleNone: "Welche Tage passen Ihnen?", // anrede: sie
    wishLead: "Wählen Sie bis zu drei Tage. Die Firma ruft Sie an und bestätigt einen Termin.", // anrede: sie
    wishLeadClient: "Wählen Sie bis zu drei Tage. {name} ruft Sie an und bestätigt einen Termin.", // anrede: sie
    wishStands: "Bis dahin gilt der vereinbarte Tag.",
    days: "Tage, die Ihnen passen", // anrede: sie
    daysHint: "Höchstens drei",
    daysFull: "Drei Tage sind gewählt. Um einen anderen zu wählen, nehmen Sie erst einen heraus.", // anrede: sie
    half: "Tageszeit",
    halfAny: "egal",
    send: "Wunsch senden",
    sent: "Ihr Wunsch ist angekommen. Die Firma meldet sich.",
    sentClient: "Ihr Wunsch ist angekommen. {name} meldet sich.",
    wish: "Ihr Wunsch vom {date}: {days}",
    wishAgain: "Ein neuer Wunsch ersetzt diesen.",
    noDays: "Bis zum Ende des Zeitraums ist kein Tag mehr frei. Bitte rufen Sie an.", // anrede: sie
    underWay: "Der Besuch hat begonnen.",
    pickDays: "Bitte wählen Sie mindestens einen Tag.", // anrede: sie
    question: "Fragen?",
    call: "Rufen Sie {name} an:", // anrede: sie
    write: "Schreiben Sie an {name}:", // anrede: sie
    gone: "Dieser Link gilt nicht mehr.",
    goneLead: "Einen neuen bekommen Sie vom Auftraggeber.", // anrede: sie
    failure: "Die Seite lässt sich gerade nicht laden.",
    offline: "Bitte prüfen Sie die Verbindung und versuchen Sie es noch einmal.", // anrede: sie
    retry: "Noch einmal versuchen",
    language: "English",
    privacy: "Diese Seite zeigt keinen Namen und keine Adresse.",
  },
};

export const terminDu: typeof terminSie = {
  termin: {
    document: "Dein Termin",
    from: "Eine Nachricht von {name}",
    agreedLead: "Dein Termin für {work}",
    whole: "Die Uhrzeit spricht die Firma mit dir ab.",
    morning: "vormittags",
    afternoon: "nachmittags",
    window: "{from} bis {until} Uhr",
    firm: "Es kommt jemand von {firm}.",
    home: "Bitte sei da, oder sorge dafür, dass jemand öffnet.",
    calendar: "In den Kalender",
    announced: "Der Termin wurde dir schriftlich angekündigt.",
    byClient: "{name} hat diesen Termin mit dir vereinbart.",
    altTitle: "Ersatztermin",
    altLead: "Statt des angekündigten Tags kannst du diesen Termin nehmen:",
    altUntil: "Wählbar bis {date}, solange er frei ist.",
    altTake: "Ersatztermin nehmen",
    altTaken: "Du hast den Ersatztermin genommen.",
    altGone: "Der Ersatztermin am {date} ist nicht mehr frei. Der angekündigte Tag bleibt.",
    altMoved: "Dein Termin ist jetzt am {date}.",
    noneLead: "Noch kein Termin für {work}",
    noneFirm: "{firm} meldet sich bei dir und vereinbart einen Tag.",
    noneNoFirm: "Eine Firma meldet sich bei dir und vereinbart einen Tag.",
    noneClient: "{name} meldet sich bei dir und vereinbart einen Termin.",
    period: "Die Arbeit ist zwischen {first} und {last} geplant.",
    periodUntil: "Die Arbeit ist bis {last} geplant.",
    done: "Die Arbeit ist erledigt. Vielen Dank!",
    cancelled: "Der Auftrag wurde abgesagt. Es kommt niemand.",
    failed: "Die Arbeit konnte nicht erledigt werden. {name} meldet sich bei dir.",
    wishTitle: "Passt dir der Tag nicht?",
    wishTitleNone: "Welche Tage passen dir?",
    wishLead: "Wähle bis zu drei Tage. Die Firma ruft dich an und bestätigt einen Termin.",
    wishLeadClient: "Wähle bis zu drei Tage. {name} ruft dich an und bestätigt einen Termin.",
    wishStands: "Bis dahin gilt der vereinbarte Tag.",
    days: "Tage, die dir passen",
    daysHint: "Höchstens drei",
    daysFull: "Drei Tage sind gewählt. Um einen anderen zu wählen, nimm erst einen heraus.",
    half: "Tageszeit",
    halfAny: "egal",
    send: "Wunsch senden",
    sent: "Dein Wunsch ist angekommen. Die Firma meldet sich.",
    sentClient: "Dein Wunsch ist angekommen. {name} meldet sich.",
    wish: "Dein Wunsch vom {date}: {days}",
    wishAgain: "Ein neuer Wunsch ersetzt diesen.",
    noDays: "Bis zum Ende des Zeitraums ist kein Tag mehr frei. Bitte ruf an.",
    underWay: "Der Besuch hat begonnen.",
    pickDays: "Bitte wähle mindestens einen Tag.",
    question: "Fragen?",
    call: "Ruf {name} an:",
    write: "Schreib an {name}:",
    gone: "Dieser Link gilt nicht mehr.",
    goneLead: "Einen neuen bekommst du vom Auftraggeber.",
    failure: "Die Seite lässt sich gerade nicht laden.",
    offline: "Bitte prüf die Verbindung und versuch es noch einmal.",
    retry: "Noch einmal versuchen",
    language: "English",
    privacy: "Diese Seite zeigt keinen Namen und keine Adresse.",
  },
};

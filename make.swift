import EventKit
let s = EKEventStore()
let sem = DispatchSemaphore(value: 0)
s.requestFullAccessToEvents { ok, e in print("swift access", ok, e as Any); sem.signal() }
_ = sem.wait(timeout: .now() + 20)
print("sources", s.sources.map { ($0.title, $0.sourceType.rawValue) })
let e = EKEvent(eventStore: s)
e.title = "Weekly sync"; e.startDate = Date().addingTimeInterval(-120); e.endDate = Date().addingTimeInterval(1800)
e.location = "https://meet.google.com/abc-defg-hij"; e.notes = "notes here"
if let c = s.defaultCalendarForNewEvents { e.calendar = c } else {
  let c = EKCalendar(for: .event, eventStore: s); c.title = "T"; c.source = s.sources.first { $0.sourceType == .local } ?? s.sources.first
  do { try s.saveCalendar(c, commit: true) } catch { print("cal", error) }
  e.calendar = c
}
do { try s.save(e, span: .thisEvent); print("saved") } catch { print("save", error) }

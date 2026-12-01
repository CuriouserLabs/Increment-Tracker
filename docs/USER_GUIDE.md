# Increment Tracker: user guide

A short guide for product owners and team leads. It covers setting the app up for a
team, reading the dashboard, and the routine that keeps the numbers right.

## 1. Set up (about 10 minutes)

The **setup guide** opens on first run, and later from **Settings → Setup guide**. Each
step is ticked off as you complete it, so you can leave and come back.

1. **Connect to Jira.**
   - Enter the Jira address and your username or email.
   - Add a token: a personal access token on Data Center, an API token on Cloud.
   - Press *Test connection*, then *Save*. The token is kept in the system keychain, not
     in the app.
2. **Pick projects.** Choose the projects your team's epics live in.
3. **Pick team boards.** Choose your team's scrum boards.
   - An increment's sprints are then the boards' sprints that fall mostly within its
     dates.
   - All work in those sprints is tracked, including bugs and support work outside the
     plan.
   - Optional but recommended.
4. **Check the fields.** Story Points, Sprint and Epic Link are found automatically.
   - Press *Check* next to Story Points. It counts how many recent issues fill that field
     in; if the count is low, pick the field your team actually uses.
   - On Jira Cloud, leave Epic Link empty.
5. **Define the increment.**
   - *Suggest from boards* fills in the name and dates from the running sprints.
   - Make sure the JQL finds your epics, usually by fix version, e.g.
     `project = PAY AND fixVersion = "Increment 25"`. If your teams plan epics with a
     custom field such as *Planned Fix Version*, use that instead:
     `project = PAY AND "Planned Fix Version" = "Increment 25"`.
   - Press *Preview*. It shows how many epics and child issues the increment would pick
     up, which epics have no child issues, and which sprints it runs in. Fix anything
     unexpected before saving.
   - If epics working in those sprints name the increment in a field the query doesn't
     check, Preview says which field and offers *Use this query*.
6. **First sync.** It takes a minute or two for a large increment.

To set up a teammate, use **Settings → Share settings → Export and copy**. They paste it
into the same box and press *Import*, then add their own token. Exports never contain a
token or any Jira data.

## 2. Read the dashboard

**Progress** is done ÷ total for the work the increment planned.
- It is measured in story points when at least 70% of items are estimated, and in items
  otherwise; the card says which.
- In-progress work counts as not done.
- Work an epic finished before the increment started doesn't count.

**Forecast** answers "will we make it?". It replays how much planned work the team
finished in each completed sprint, 2,000 times over the sprints left. It shows:
- the share of the scope finished by the end date in 85% of those runs — the number to
  commit to;
- the median share, and when everything is likely done.

It appears once two sprints have closed. The shaded band on the burn-up is the same
forecast drawn over time.

**Scope change** compares today's scope with the scope recorded at the increment start.
The Scope page lists what was added, removed and re-estimated.

**Unplanned work** is the share of the sprints taken by work outside the increment's
epics. This is the usual reason planned work slips.

**The delivery board** groups the planned epics by status, in Jira rank order:
- **Off track:** less than a 50% chance of finishing by its due date;
- **At risk:** a 50–85% chance;
- **On track:** 85% or more;
- **Done.**

The chance assumes the team works through the epics in rank order, so **reordering the
backlog in Jira changes the board**. An epic's due date is its own end date, else the
increment end. Hover over a status for the reasoning.

**Insights** call out what needs attention: off-track epics, a likely miss, heavy
unplanned work, spillover, owner overload, and data problems. Click one to see the
evidence.

**Say/Do** shows what the team committed at each sprint start against what it finished.
**Velocity** is everything finished in the sprint.

**Copy summary** puts a short status update on the clipboard for Slack, Teams or email.
**Print / PDF** prints the dashboard; choose "Save as PDF" in the print dialog.

## 3. Plan the epics

**Epic plan** lays the increment's epics out on its timeline, one row per epic in Jira
rank order, under the sprints. Use it at increment planning, the way you'd use a
whiteboard.

- **Plan an epic:** click its empty row under a sprint to plan it for that sprint, or
  drag across the dates.
- **Move or resize:** drag a bar to move it; drag either end to change its start or end.
  Edges snap to sprint boundaries; hold *Alt* to place them freely.
- **Exact dates:** click a bar to type the start and end, or to remove the epic from the
  plan. With a bar selected, the arrow keys move it a day and *Shift* + arrows move its end.
- **Overlaps:** the *In parallel* row counts the open epics running on each day.
- **Save plan** keeps the changes; **Discard** drops them. Unsaved changes survive moving
  between pages, and a dot on *Epic plan* in the sidebar says there are some.

Each epic has its own colour, the same on every page: its *Epic Colour* in Jira when it
has one, otherwise a colour the app picks so that epics side by side differ. Solid bars
are planned here; faded bars with an outline use Jira's dates. When a plan differs from
Jira, a dashed outline shows Jira's dates.

**How the dates are used.** Every screen (delivery board, timeline, data health) uses the
planned dates. Epics without a plan keep Jira's dates. If someone changes an epic's dates
in Jira after it was planned here, the next sync takes Jira's dates and says so.

**Update Jira.** When your Jira account may edit the epics' start and end date fields,
the page offers *Update Jira* for planned dates that Jira doesn't have yet. It asks first,
then sets those two fields on each epic; Jira records the change in the epic's history.
Without edit rights, the page says why, and the plan stays in the app. The fields are the
ones under Settings → Field mapping, usually *Target start* and *Target end*.

## 4. Other pages

- **Epics:** every epic with its status, progress, forecast finish and blocked count.
  Filter to at-risk epics or by owner. Click an epic for its issues by sprint.
- **Sprints:** commitment and completion per sprint. The **Spillover** tab lists work
  that keeps moving from sprint to sprint.
- **Blockers:** blocked work, and work in progress for longer than a sprint, oldest
  first.
- **What changed:** the last 7 or 14 days, ready for a stand-up or stakeholder update.
  It shows progress then and now, plus what finished, was reopened or was created.
- **Data health:** what makes the numbers less trustworthy, such as unestimated issues,
  epics without child issues or dates, and work with no epic. Each item has an
  *Open in Jira* button so you can fix it there.

Most lists have **Open in Jira ↗**, which opens the same issues as a Jira search so you
can bulk-edit or assign them.

## 5. Keep the numbers right

- **Sync:** the app syncs when it opens if the data is over an hour old. You can also set
  an interval under Settings → Sync, or press Sync. Cancel stops a sync without changing
  anything.
- **Sync log:** Settings → Sync lists each sync and, if it failed, what to do.
- **Start-of-increment sync:** sync on or soon after the increment's first day. That sync
  records the scope baseline. If the dates change, the baseline is retaken at the next
  sync.
- **Data health:** check it each sprint. Estimates, child issues and epic dates all feed
  the forecast.
- **Thresholds:** adjust them under Settings → Thresholds if your team reads risk
  differently, e.g. "on track" at 80% instead of 85%.
- **Next increment:** use *Clone* on the current increment, or *Suggest from boards* when
  its sprints exist in Jira.

## 6. Known limits

- Sub-tasks are not tracked.
- The app changes Jira only when you press *Update Jira* on the Epic plan page, and then
  only the epics' start and end date fields.
- The epic plan lives in this app's local database. Teammates see it when it's in Jira
  (via *Update Jira*), not before.
- Every sync re-reads the whole increment, so a large one takes a minute or two.
- Blockers come only from the blocked statuses set in Settings. Jira's *Flagged* field
  and "is blocked by" links are not read.
- "What changed" is rebuilt from issue history, so it can't show issues moved out of
  sprints or epics that newly became at risk.

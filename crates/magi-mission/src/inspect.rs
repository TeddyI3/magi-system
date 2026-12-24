//! The course of an audit: the auditors examine the project, each on its share; what one of
//! them left aside goes to another, if the user agrees; then each checks what the others
//! found. What they say, and how it is put together, is in [`crate::audit`].

use crate::audit::{self, Audit};
use crate::flow::{Flow, hide};
use crate::{Event, Phase, Report, mock, prompts, trial};
use magi_angels::{Agent, Order};
use magi_text as text;
use magi_text::fence::Fence;

impl Flow<'_> {
    /// Something is examined: the auditors, each on its share, then each on what another found.
    pub(crate) fn audit(&self, r: &mut Report) -> Result<(), String> {
        r.rounds = 1;
        self.emit(Event::Phase(Phase::Auditing, 1));
        let mut auditors = r.crew.raguel.clone();
        let shares = audit::shares(auditors.len());
        let work: Vec<(&Agent, &(String, String))> = auditors.iter().zip(&shares).collect();
        let reports = self.host.together(&work, |_, (a, share)| self.examine(a, share, shares.len() > 1));
        self.check_stop()?;
        // What somebody left aside, whatever the reason.
        let (mut asked, mut others) = (0, Vec::new());
        for (i, (report, a)) in reports.iter().zip(&auditors).enumerate() {
            let why = match report {
                Ok(found) if found.extent == audit::Extent::Nothing => &found.covered,
                Ok(_) => continue,
                Err(e) => e,
            };
            others.extend(self.other_auditor(r, &mut asked, (a.id(), &shares[i].0, why))?.map(|other| (i, other)));
        }
        let mut reports: Vec<Option<audit::Report>> = reports.into_iter().map(Result::ok).collect();
        if !others.is_empty() {
            self.emit(Event::Phase(Phase::Auditing, 1));
            let again = self.host.together(&others, |_, (i, a)| self.examine(a, &shares[*i], true));
            self.check_stop()?;
            for ((i, a), found) in others.into_iter().zip(again) {
                if let Some(found) = found.ok().filter(|f| f.extent != audit::Extent::Nothing) {
                    reports[i] = Some(found);
                    if auditors.iter().all(|b| b.id() != a.id()) {
                        auditors.push(a);
                    }
                }
            }
        }
        let missing: Vec<String> =
            reports.iter().zip(&shares).filter(|(r, _)| r.is_none()).map(|(_, (name, _))| name.clone()).collect();
        let reports: Vec<audit::Report> = reports.into_iter().flatten().collect();
        if reports.is_empty() {
            return Err("no auditor gave a report: see what each one says above".into());
        }
        if !missing.is_empty() {
            r.problems.push(format!("{} of {} auditors gave no report", missing.len(), shares.len()));
        }
        for left in reports.iter().filter(|r| r.extent == audit::Extent::Nothing) {
            let said = text::one_line(&left.covered, 200);
            r.problems.push(format!("{} did not examine {}: {said}", left.by.name(), left.area));
        }
        let mut found = Audit::gather(reports, missing, &self.brief.before);
        let duties = found.duties(&auditors);
        if !duties.is_empty() {
            self.emit(Event::Phase(Phase::Checking, 1));
        }
        let answers = self.host.together(&duties, |_, duty| {
            let (a, n) = (&duty.checker, duty.check.len());
            let task = format!("{} found by others", trial::problems(n));
            let answers = self.host.send(a, &task, |desk| {
                if a.is_mock() {
                    return Ok(mock::check(n));
                }
                let (theirs, own) = found.told(duty);
                let user = prompts::check_request(&hide(a, &theirs), &hide(a, &own), &Fence::new());
                let system = prompts::check_system(a, !own.is_empty());
                let order = Order { system: &system, user: &user, schema: Some(&audit::check_schema()) };
                audit::parse_checks(&desk.call(&order)?.text)
            });
            if let Ok(list) = &answers {
                let refuted = list.iter().filter(|x| x.verdict == audit::Verdict::Refuted).count();
                self.emit(Event::Checked { by: a.id(), findings: n, refuted });
            }
            answers
        });
        self.check_stop()?;
        let mut why: Vec<String> = Vec::new();
        let mut said = Vec::new();
        for (duty, answers) in duties.into_iter().zip(answers) {
            match answers {
                Ok(list) => said.push((duty, list)),
                Err(e) => why.push(format!("{}: {e}", duty.checker.name())),
            }
        }
        found.settle(&said);
        // A checker that failed, one that skipped some, or nobody else to ask.
        let alone = found.found.iter().filter(|f| f.check.is_none()).count();
        if alone > 0 {
            let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join("; ")) };
            self.trouble(format!("{} checked by nobody else{why}", trial::problems(alone)));
        }
        r.audit = Some(found);
        Ok(())
    }

    /// One auditor on its share, and on the problems that were known.
    fn examine(&self, a: &Agent, (name, share): &(String, String), others: bool) -> Result<audit::Report, String> {
        let known = &self.brief.before.open;
        let report = self.host.send(a, name, |desk| {
            if a.is_mock() {
                return Ok(mock::audit(a.id(), name, &self.brief.said));
            }
            let system = prompts::audit_system(a, share, others, !known.is_empty());
            let list = known.iter().enumerate().map(|(i, x)| format!("{} {}", i + 1, x.wire()));
            let list = hide(a, &list.collect::<Vec<_>>().join("\n"));
            let user = prompts::audit_request(&self.brief.task, &self.files, &list, &Fence::new());
            let order = Order { system: &system, user: &user, schema: Some(&audit::schema(!known.is_empty())) };
            audit::parse(&desk.call(&order)?.text, a.id(), name)
        });
        match &report {
            Ok(found) => self.emit(Event::Audited(found.clone())),
            Err(e) => self.trouble(format!("nobody examined {name} ({e})")),
        }
        report
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! `pin`, `unpin`, `budget` and `maintain`: the owner's side of adaptive decay. The MCP server has none of these.

use std::io::Write;

use sageant::{
    Actor, Applied, Change, DecayMaintainer, DecayParams, DecayStore, Maintainer, Plan, Regime,
    Timestamp, Why, Writer,
};

use super::{App, Failure, fail, now};

pub(super) fn pin(app: &mut App, id: &str) -> Result<(), Failure> {
    let id = app.resolve(id)?;
    app.store.pin(&id)?;
    eprintln!("pinned {}", id.as_str());
    Ok(())
}

pub(super) fn unpin(app: &mut App, id: &str) -> Result<(), Failure> {
    let id = app.resolve(id)?;
    app.store.unpin(&id)?;
    eprintln!("unpinned {}", id.as_str());
    Ok(())
}

pub(super) fn budget(
    app: &mut App,
    collection: Option<&str>,
    bytes: Option<u64>,
    out: &mut impl Write,
) -> Result<(), Failure> {
    match collection {
        Some(collection) => app.store.set_budget(collection, bytes)?,
        None => {
            for (collection, bytes) in app.store.budgets()? {
                writeln!(out, "{collection}  {bytes} bytes").ok();
            }
        }
    }
    Ok(())
}

/// How a plan is applied. A test swaps it for one that makes a step fail, which a real store does not do on demand.
type ApplyFn = fn(&DecayMaintainer, &mut dyn Writer, &Plan, &Actor, Timestamp) -> Applied;

pub(super) fn maintain(
    app: &mut App,
    only: Option<&str>,
    dry_run: bool,
    out: &mut impl Write,
) -> Result<(), Failure> {
    maintain_with(app, only, dry_run, out, |m, w, plan, actor, at| {
        m.apply(w, plan, actor, at)
    })
}

fn maintain_with(
    app: &mut App,
    only: Option<&str>,
    dry_run: bool,
    out: &mut impl Write,
    apply: ApplyFn,
) -> Result<(), Failure> {
    let collections: Vec<String> = match only {
        Some(c) => vec![c.to_owned()],
        None => app.store.budgets()?.into_iter().map(|(c, _)| c).collect(),
    };
    if collections.is_empty() {
        writeln!(
            out,
            "no collection has a budget; nothing to do (see `sageant budget`)"
        )
        .ok();
    }
    let at = now();
    let mut failed = 0;
    for collection in collections {
        let Some(maintainer) =
            DecayMaintainer::load(&app.store, &collection, DecayParams::default(), at)?
        else {
            return Err(fail(format!("{collection} has no budget")));
        };
        let report = maintainer.report(&app.store)?;
        let regime = match report.regime() {
            Regime::Comfortable => "comfortable",
            Regime::Pressured => "pressured",
            Regime::Emergency => "emergency",
            _ => "unknown",
        };
        writeln!(
            out,
            "{collection}: {} of {} bytes active ({regime}), target {}, {} pinned",
            report.active_bytes(),
            report.budget(),
            report.target_bytes(),
            report.pinned_bytes()
        )
        .ok();
        for step in report.plan().steps() {
            if let (Change::Archive { id }, Why::Decay { worth_bp, .. }) =
                (step.change(), step.why())
            {
                writeln!(out, "  archive {}  worth {worth_bp} bp", id.as_str()).ok();
            }
        }
        let planned = report.plan().steps().len();
        if dry_run {
            writeln!(
                out,
                "  would archive {planned}, leaving {} bytes",
                report.bytes_after()
            )
            .ok();
        } else {
            let applied = apply(&maintainer, &mut app.store, report.plan(), &app.actor, at);
            writeln!(out, "  archived {}", applied.applied()).ok();
            for (index, e) in applied.failed() {
                eprintln!("sageant: step {index} of {collection} failed: {e}");
            }
            failed += applied.failed().len();
        }
    }
    if failed > 0 {
        return Err(fail(format!("{failed} archives failed")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sageant::{NewChunk, Origin};

    fn app_over_budget() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::open(dir.path()).unwrap();
        for text in [
            "aaaaaaaaaaaaaaaaaaaa",
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
            "cccccccccccccccccccccccccccccc",
        ] {
            app.store
                .put(
                    NewChunk::new("notes", "note", text, Origin::User, "cli"),
                    Timestamp(1),
                )
                .unwrap();
        }
        app.store.set_budget("notes", Some(100)).unwrap();
        (dir, app)
    }

    /// Forgets the chunk the plan would archive, so the archive step that follows cannot succeed.
    fn apply_after_forgetting(
        m: &DecayMaintainer,
        w: &mut dyn Writer,
        plan: &Plan,
        actor: &Actor,
        at: Timestamp,
    ) -> Applied {
        for step in plan.steps() {
            if let Change::Archive { id } = step.change() {
                w.forget(id, actor, "test", None, at).unwrap();
            }
        }
        m.apply(w, plan, actor, at)
    }

    #[test]
    fn a_step_that_fails_is_reported_and_the_command_fails_with_the_count() {
        let (_dir, mut app) = app_over_budget();
        let mut out = Vec::new();
        let r = maintain_with(&mut app, None, false, &mut out, apply_after_forgetting);
        let text = String::from_utf8(out).unwrap();
        let e = r.expect_err("a failed archive step makes the command fail");
        assert!(
            format!("{e:?}").contains("1 archives failed"),
            "{e:?} / {text}"
        );
        assert!(text.contains("archived 0"), "{text}");
    }

    #[test]
    fn two_collections_with_a_failed_step_each_are_counted_together() {
        let (_dir, mut app) = app_over_budget();
        for text in [
            "dddddddddddddddddddd",
            "eeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
            "ffffffffffffffffffffffffffffff",
        ] {
            app.store
                .put(
                    NewChunk::new("more", "note", text, Origin::User, "cli"),
                    Timestamp(1),
                )
                .unwrap();
        }
        app.store.set_budget("more", Some(100)).unwrap();
        let mut out = Vec::new();
        let e = maintain_with(&mut app, None, false, &mut out, apply_after_forgetting)
            .expect_err("both collections fail a step");
        assert!(format!("{e:?}").contains("2 archives failed"), "{e:?}");
    }

    #[test]
    fn a_plan_that_applies_cleanly_succeeds() {
        let (_dir, mut app) = app_over_budget();
        let mut out = Vec::new();
        maintain_with(&mut app, None, false, &mut out, |m, w, p, a, t| {
            m.apply(w, p, a, t)
        })
        .unwrap();
        assert!(String::from_utf8(out).unwrap().contains("archived 1"));
    }
}

// SPDX-License-Identifier: MIT OR Apache-2.0
//! `pin`, `unpin`, `budget` and `maintain`: the owner's side of adaptive decay. The MCP server has none of these.

use std::io::Write;

use sageant::{Change, DecayMaintainer, DecayParams, DecayStore, Maintainer, Regime, Why};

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

pub(super) fn maintain(
    app: &mut App,
    only: Option<&str>,
    dry_run: bool,
    out: &mut impl Write,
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
            let applied = maintainer.apply(&mut app.store, report.plan(), &app.actor, at);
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

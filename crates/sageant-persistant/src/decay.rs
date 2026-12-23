// SPDX-License-Identifier: MIT OR Apache-2.0
//! Owner pins (`p/<id>`) and per-collection budgets (`b/<collection>`, decimal bytes) on PersistAnt (ROADMAP X2).
//!
//! Neither is an audited write: they are the owner's settings. Every change requires and bumps one counter
//! (`m/pgen`), so two writers can never together take the pins of a collection over half of its budget. A pin also
//! requires the chunk's head unchanged, and `forget` and `purge` delete `p/<id>` by name, so a pin never outlives
//! its chunk.

use std::collections::BTreeSet;

use persistant::kv::BatchOp;
use sageant::{ChunkId, DecayStore, Error, check_pin_cap, pinned_bytes};

use crate::{GEN_RETRIES, NO_TTL, PersistStore, bumped, head_key, kv_error};

const PIN_GENERATION: &str = "m/pgen";

pub(crate) fn pin_key(id: &ChunkId) -> String {
    format!("p/{}", id.as_str())
}

fn budget_key(collection: &str) -> String {
    format!("b/{collection}")
}

fn parse_budget(bytes: &[u8]) -> Result<u64, Error> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|t| t.parse().ok())
        .filter(|b| *b > 0)
        .ok_or(Error::Corrupt("budget"))
}

impl PersistStore {
    /// Run `change` against fresh state and commit what it returns, retrying if another writer changed a pin, a
    /// budget or (for a pin) the chunk. `hook` runs once between the reads and the commit, for tests.
    fn change_settings(
        &self,
        hook: Option<&dyn Fn()>,
        change: &dyn Fn(&Self) -> Result<Vec<BatchOp>, Error>,
    ) -> Result<(), Error> {
        for attempt in 0..GEN_RETRIES {
            let generation = self.read(PIN_GENERATION)?;
            let mut ops = vec![
                BatchOp::Require {
                    key: PIN_GENERATION.to_owned(),
                    expected: generation.clone(),
                },
                BatchOp::Put {
                    key: PIN_GENERATION.to_owned(),
                    value: bumped(generation.as_ref())?,
                    ttl: NO_TTL,
                },
            ];
            ops.extend(change(self)?);
            if attempt == 0
                && let Some(hook) = hook
            {
                hook();
            }
            if self.apply(&ops, &[])? {
                return Ok(());
            }
        }
        Err(Error::Backend("settings contention".to_owned()))
    }

    /// The operations that pin `id`, checked against its collection's budget.
    fn pin_ops(&self, id: &ChunkId) -> Result<Vec<BatchOp>, Error> {
        let head = self.head(id)?.ok_or_else(|| self.missing(id))?;
        let collection = self.load(id, head)?.collection().to_owned();
        if let Some(budget) = DecayStore::budget(self, &collection)? {
            let mut pins = DecayStore::pins(self)?;
            pins.insert(id.clone());
            check_pin_cap(pinned_bytes(self, &pins, &collection)?, budget)?;
        }
        Ok(vec![
            BatchOp::Require {
                key: head_key(id),
                expected: Some(head.to_string().into_bytes()),
            },
            BatchOp::Put {
                key: pin_key(id),
                value: b"1".to_vec(),
                ttl: NO_TTL,
            },
        ])
    }

    /// [`DecayStore::pin`], running `hook` once after the reads and before the commit. Test only.
    #[doc(hidden)]
    #[cfg(feature = "test-hooks")]
    pub fn pin_with_hook_for_test(&self, id: &ChunkId, hook: &dyn Fn()) -> Result<(), Error> {
        self.change_settings(Some(hook), &|s| s.pin_ops(id))
    }
}

impl DecayStore for PersistStore {
    fn set_budget(&mut self, collection: &str, bytes: Option<u64>) -> Result<(), Error> {
        if bytes == Some(0) {
            return Err(Error::Invalid("budget"));
        }
        self.change_settings(None, &|s| {
            let key = budget_key(collection);
            let Some(bytes) = bytes else {
                return Ok(vec![BatchOp::Delete { key }]);
            };
            let pins = DecayStore::pins(s)?;
            check_pin_cap(pinned_bytes(s, &pins, collection)?, bytes)?;
            Ok(vec![BatchOp::Put {
                key,
                value: bytes.to_string().into_bytes(),
                ttl: NO_TTL,
            }])
        })
    }

    fn budget(&self, collection: &str) -> Result<Option<u64>, Error> {
        self.read(&budget_key(collection))?
            .map(|b| parse_budget(&b))
            .transpose()
    }

    fn budgets(&self) -> Result<Vec<(String, u64)>, Error> {
        self.scan_keys("b/")?
            .into_iter()
            .map(|key| {
                let value = self.kv.get(&key).map_err(kv_error)?;
                let bytes = parse_budget(&value.ok_or(Error::Corrupt("budget"))?)?;
                Ok((key["b/".len()..].to_owned(), bytes))
            })
            .collect()
    }

    fn pin(&mut self, id: &ChunkId) -> Result<(), Error> {
        self.change_settings(None, &|s| s.pin_ops(id))
    }

    fn unpin(&mut self, id: &ChunkId) -> Result<(), Error> {
        self.change_settings(None, &|s| {
            s.head(id)?.ok_or_else(|| s.missing(id))?;
            Ok(vec![BatchOp::Delete { key: pin_key(id) }])
        })
    }

    fn pins(&self) -> Result<BTreeSet<ChunkId>, Error> {
        self.scan_keys("p/")?
            .into_iter()
            .map(|key| ChunkId::parse(&key["p/".len()..]))
            .collect()
    }
}

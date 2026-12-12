use std::cmp::Reverse;
use std::error::Error as StdError;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;
use legis::client::Client;
use legis::model::{Member, NameQuery};
use legis::service::{Legis, Snapshot};
use legis_cache::db::{self, Db};
use legis_cache::store::Store;
use legis_core::http::ApiKey;
use legis_core::ids::{BioguideId, Chamber};
use legis_report::member::MemberReport;
use pyo3::create_exception;
use pyo3::exceptions::{PyException, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use serde::Serialize;

create_exception!(legis, LegisError, PyException);
create_exception!(legis, NotCachedError, LegisError);
create_exception!(legis, ApiError, LegisError);
create_exception!(legis, NetworkError, LegisError);

#[pyclass(name = "Legis", module = "legis._legis", frozen)]
struct PyLegis {
    store: Mutex<Store>,
    #[pyo3(get)]
    db: PathBuf,
    #[pyo3(get)]
    offline: bool,
}

#[pymethods]
impl PyLegis {
    #[new]
    #[pyo3(signature = (db=None, *, offline=false, api_key=None))]
    fn new(
        py: Python<'_>,
        db: Option<PathBuf>,
        offline: bool,
        api_key: Option<String>,
    ) -> PyResult<Self> {
        // Offline never reads the key, from the argument or the environment.
        let legis = if offline {
            None
        } else {
            let key = api_key
                .or_else(|| std::env::var("LEGIS_API_KEY").ok())
                .unwrap_or_default();
            let key = ApiKey::new(key).map_err(|_| {
                LegisError::new_err(
                    "set LEGIS_API_KEY or pass api_key= (get a key at https://api.congress.gov/sign-up/)",
                )
            })?;
            Some(Legis::new(Client::default(), key))
        };
        let path = match db {
            Some(path) => path,
            None => db::default_path().map_err(|e| to_py(py, e))?,
        };
        let store = py
            .detach(|| match legis {
                Some(legis) => Db::create(&path).map(|db| Store::online(db, legis)),
                None => Db::open_existing(&path).map(Store::offline),
            })
            .map_err(|e| to_py(py, e))?;
        Ok(Self {
            store: Mutex::new(store),
            db: path,
            offline,
        })
    }

    fn refresh_members(&self, py: Python<'_>) -> PyResult<usize> {
        py.detach(|| self.store().refresh_current_members())
            .map_err(|e| to_py(py, e))
    }

    fn refresh_member(&self, py: Python<'_>, id: &str) -> PyResult<()> {
        let id = parse_id(id)?;
        py.detach(|| self.store().refresh_member(&id))
            .map_err(|e| to_py(py, e))
    }

    #[pyo3(signature = (chamber=None))]
    fn members(&self, py: Python<'_>, chamber: Option<&str>) -> PyResult<String> {
        let chamber = match chamber {
            None => None,
            Some("Senate") => Some(Chamber::Senate),
            Some("House") => Some(Chamber::House),
            Some(other) => {
                return Err(PyValueError::new_err(format!(
                    "chamber must be \"Senate\", \"House\", or None, not {other:?}"
                )));
            }
        };
        let mut members = py
            .detach(|| self.store().current_members())
            .map_err(|e| to_py(py, e))?;
        if let Some(chamber) = chamber {
            members.value.retain(|m| m.chamber == chamber);
        }
        // As `legis members`: by state, district, and name; senators before House members.
        members.value.sort_by(|a, b| {
            (
                a.chamber == Chamber::House,
                a.state.code(),
                a.district,
                &a.name_inverted,
            )
                .cmp(&(
                    b.chamber == Chamber::House,
                    b.state.code(),
                    b.district,
                    &b.name_inverted,
                ))
        });
        Ok(json(&members))
    }

    fn search(&self, py: Python<'_>, name: &str) -> PyResult<String> {
        let query = NameQuery::new(name)
            .ok_or_else(|| PyValueError::new_err("give a name to search for"))?;
        let mut found = py
            .detach(|| self.store().search(&query))
            .map_err(|e| to_py(py, e))?;
        sort_found(&mut found.value);
        Ok(json(&found))
    }

    fn member(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        let id = parse_id(id)?;
        let member = py
            .detach(|| self.store().member(&id))
            .map_err(|e| to_py(py, e))?;
        Ok(json(&member))
    }

    fn recent_sponsored(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        let id = parse_id(id)?;
        let bills = py
            .detach(|| self.store().recent_sponsored(&id))
            .map_err(|e| to_py(py, e))?;
        Ok(json(&bills))
    }

    fn report<'py>(&self, py: Python<'py>, id: &str) -> PyResult<Bound<'py, PyBytes>> {
        let report = self.member_report(py, id)?;
        let pdf = py
            .detach(|| legis_report::render(&report))
            .map_err(|e| LegisError::new_err(message(&e)))?;
        Ok(PyBytes::new(py, &pdf))
    }

    fn report_data(&self, py: Python<'_>, id: &str) -> PyResult<String> {
        let report = self.member_report(py, id)?;
        let data =
            legis_report::data_json(&report).map_err(|e| LegisError::new_err(message(&e)))?;
        Ok(String::from_utf8(data).expect("serde_json writes UTF-8"))
    }
}

impl PyLegis {
    // A panic while locked can't leave the cache half-written (writes are transactions).
    fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn member_report(&self, py: Python<'_>, id: &str) -> PyResult<MemberReport> {
        let id = parse_id(id)?;
        let (member, bills) = py
            .detach(|| {
                let mut store = self.store();
                Ok::<_, legis_cache::error::Error>((
                    store.member(&id)?,
                    store.recent_sponsored(&id)?,
                ))
            })
            .map_err(|e| to_py(py, e))?;
        Ok(MemberReport::new(&member, &bills, Timestamp::now()))
    }
}

// As `legis search`: current members first, then the most recently serving.
fn sort_found(members: &mut [Member]) {
    members.sort_by_cached_key(|m| {
        let last = m.terms.last().map(|t| t.end_year.unwrap_or(u16::MAX));
        (
            Reverse(m.is_current),
            Reverse(last),
            m.name_inverted.clone(),
        )
    });
}

fn parse_id(id: &str) -> PyResult<BioguideId> {
    id.parse()
        .map_err(|e: legis_core::ids::IdError| PyValueError::new_err(e.to_string()))
}

fn json<T: Serialize>(snapshot: &Snapshot<T>) -> String {
    serde_json::to_string(snapshot).expect("domain types serialize")
}

fn to_py(py: Python<'_>, e: legis_cache::error::Error) -> PyErr {
    use legis::error::Error as Legis;
    use legis_cache::error::Error as Cache;
    use legis_core::error::Error as Core;

    let text = message(&e);
    match e {
        Cache::NotFound { .. } | Cache::NoDatabase { .. } => NotCachedError::new_err(text),
        Cache::Legis(Legis::Core(Core::Http { status, .. })) => {
            let err = ApiError::new_err(text);
            if let Err(e) = err.value(py).setattr("status", status) {
                return e;
            }
            err
        }
        Cache::Legis(Legis::Transport { .. }) => NetworkError::new_err(text),
        _ => LegisError::new_err(text),
    }
}

// The error and its causes, joined.
fn message(e: &dyn StdError) -> String {
    let mut text = e.to_string();
    let mut source = e.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

#[pymodule]
fn _legis(m: &Bound<'_, PyModule>) -> PyResult<()> {
    let py = m.py();
    m.add_class::<PyLegis>()?;
    m.add("LegisError", py.get_type::<LegisError>())?;
    m.add("NotCachedError", py.get_type::<NotCachedError>())?;
    m.add("ApiError", py.get_type::<ApiError>())?;
    m.add("NetworkError", py.get_type::<NetworkError>())?;
    Ok(())
}

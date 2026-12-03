//! `IClassFactory` for both handlers.

use std::ffi::c_void;

use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_POINTER};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::core::{BOOL, GUID, IUnknown, Interface, Result, implement};

use crate::{LIVE_OBJECTS, ObjectGuard};

#[derive(Clone, Copy)]
pub enum Kind {
    Modern,
    Classic,
}

#[implement(IClassFactory)]
pub struct Factory {
    kind: Kind,
    _guard: ObjectGuard,
}

impl Factory {
    pub fn new(kind: Kind) -> Self {
        Self { kind, _guard: ObjectGuard::new() }
    }
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: windows::core::Ref<'_, IUnknown>,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> Result<()> {
        if ppv.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: non-null checked.
        unsafe { *ppv = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        // SAFETY: valid IID pointer from COM.
        let iid = unsafe { *riid };
        let unknown: IUnknown = match self.kind {
            Kind::Modern => crate::modern::ModernCommand::new().into(),
            Kind::Classic => crate::classic::ClassicMenu::new().into(),
        };
        // SAFETY: `ppv` is a valid out pointer.
        unsafe { unknown.query(&iid, ppv).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            LIVE_OBJECTS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        } else {
            LIVE_OBJECTS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        }
        Ok(())
    }
}

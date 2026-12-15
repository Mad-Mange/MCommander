//! Folder-view context for Shell extensions populating a background menu.

use std::ffi::c_void;
use windows::Win32::Foundation::{E_NOINTERFACE, E_NOTIMPL, E_POINTER, HWND, POINT};
use windows::Win32::System::Com::{IServiceProvider, IServiceProvider_Impl};
use windows::Win32::System::Ole::{IObjectWithSite, IOleWindow, IOleWindow_Impl};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{IContextMenu, IFolderView, IFolderView_Impl, IShellFolder, IShellItemArray, SVGIO_BACKGROUND, SVGIO_SELECTION, SVGIO_TYPE_MASK, _SVGIO};
use windows_core::{BOOL, GUID, IUnknown, IUnknownImpl, Interface, Result, implement};

pub(super) struct MenuSiteRegistration(IObjectWithSite);

impl MenuSiteRegistration {
    pub(super) fn attach(menu: &IContextMenu, hwnd: HWND, folder: IShellFolder, items: IShellItemArray) -> Option<Self> {
        let target = menu.cast::<IObjectWithSite>().ok()?;
        let site: IServiceProvider = FolderMenuSite { hwnd, folder, items }.into();
        unsafe { target.SetSite(&site) }.ok()?;
        Some(Self(target))
    }
}

impl Drop for MenuSiteRegistration {
    fn drop(&mut self) {
        unsafe { let _ = self.0.SetSite(None::<&IUnknown>); }
    }
}

#[implement(IServiceProvider, IFolderView, IOleWindow)]
struct FolderMenuSite {
    hwnd: HWND,
    folder: IShellFolder,
    items: IShellItemArray,
}

fn is_menu_target(flags: &_SVGIO) -> bool {
    matches!(_SVGIO(flags.0 & SVGIO_TYPE_MASK.0), SVGIO_BACKGROUND | SVGIO_SELECTION)
}

impl IServiceProvider_Impl for FolderMenuSite_Impl {
    fn QueryService(&self, service: *const GUID, riid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if out.is_null() || service.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            out.write(std::ptr::null_mut());
            // SID_SFolderView is an alias of IID_IFolderView in the Windows SDK.
            if *service == IFolderView::IID || *service == IOleWindow::IID {
                self.QueryInterface(riid, out).ok()
            } else {
                Err(E_NOINTERFACE.into())
            }
        }
    }
}

impl IOleWindow_Impl for FolderMenuSite_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.hwnd)
    }

    fn ContextSensitiveHelp(&self, _: BOOL) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IFolderView_Impl for FolderMenuSite_Impl {
    fn GetFolder(&self, riid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if riid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { self.folder.query(riid, out).ok() }
    }

    fn ItemCount(&self, flags: &_SVGIO) -> Result<i32> {
        if is_menu_target(flags) { Ok(1) } else { Err(E_NOTIMPL.into()) }
    }

    fn Items(&self, flags: &_SVGIO, riid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if riid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            out.write(std::ptr::null_mut());
            if is_menu_target(flags) {
                // Give access to queries the view for its target when the submenu opens.
                self.items.query(riid, out).ok()
            } else {
                Err(E_NOTIMPL.into())
            }
        }
    }

    // The site supplies the folder targeted by the menu, not a file-list control.
    fn GetCurrentViewMode(&self) -> Result<u32> { Err(E_NOTIMPL.into()) }
    fn SetCurrentViewMode(&self, _: u32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn Item(&self, _: i32) -> Result<*mut ITEMIDLIST> { Err(E_NOTIMPL.into()) }
    fn GetSelectionMarkedItem(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn GetFocusedItem(&self) -> Result<i32> { Err(E_NOTIMPL.into()) }
    fn GetItemPosition(&self, _: *const ITEMIDLIST) -> Result<POINT> { Err(E_NOTIMPL.into()) }
    fn GetSpacing(&self, _: *mut POINT) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn GetDefaultSpacing(&self) -> Result<POINT> { Err(E_NOTIMPL.into()) }
    fn GetAutoArrange(&self) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn SelectItem(&self, _: i32, _: u32) -> Result<()> { Err(E_NOTIMPL.into()) }
    fn SelectAndPositionItems(&self, _: u32, _: *const *const ITEMIDLIST, _: *const POINT, _: u32) -> Result<()> { Err(E_NOTIMPL.into()) }
}

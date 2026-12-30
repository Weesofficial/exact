use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    core::{Result, HSTRING, PCWSTR},
    Win32::{Foundation::ERROR_CANCELLED, System::Com::*, UI::Shell::*},
};

/// Choose one folder or several files matching a named filter. Cancel returns no paths.
pub fn choose(title: &str, files: Option<(&str, &str)>) -> Result<Vec<PathBuf>> {
    select(title, files.as_slice(), true, show)
}

/// Choose one existing file matching a named filter. Cancel returns None.
pub fn choose_file(title: &str, filter: (&str, &str)) -> Result<Option<PathBuf>> {
    one(select(title, &[filter], false, show)?)
}

fn show(dialog: &IFileOpenDialog) -> Result<()> {
    unsafe { dialog.Show(None) }
}

fn one(mut paths: Vec<PathBuf>) -> Result<Option<PathBuf>> {
    if paths.len() > 1 {
        return Err(windows::Win32::Foundation::E_UNEXPECTED.into());
    }
    Ok(paths.pop())
}

/// Sort leaf names for display in Windows shell order. Use exact names for identity.
/// The shell comparison can change between Windows releases.
pub fn sort_file_names(names: &mut Vec<String>) {
    let mut keyed: Vec<_> = names
        .drain(..)
        .map(|name| (HSTRING::from(name.as_str()), name))
        .collect();
    keyed.sort_unstable_by(|(a, left), (b, right)| {
        // The strings own terminated UTF-16 buffers throughout the call.
        let order = unsafe { StrCmpLogicalW(a, b) };
        order.cmp(&0).then_with(|| left.cmp(right))
    });
    names.extend(keyed.into_iter().map(|(_, name)| name));
}

pub(crate) fn select(
    title: &str,
    files: &[(&str, &str)],
    multiple: bool,
    present: impl FnOnce(&IFileOpenDialog) -> Result<()>,
) -> Result<Vec<PathBuf>> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetTitle(&HSTRING::from(title))?;
            let selection = if !files.is_empty() {
                let labels: Vec<_> = files
                    .iter()
                    .map(|&(name, spec)| (HSTRING::from(name), HSTRING::from(spec)))
                    .collect();
                let filters: Vec<_> = labels
                    .iter()
                    .map(|(name, spec)| Common::COMDLG_FILTERSPEC {
                        pszName: PCWSTR(name.as_ptr()),
                        pszSpec: PCWSTR(spec.as_ptr()),
                    })
                    .collect();
                dialog.SetFileTypes(&filters)?;
                if multiple {
                    FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST
                } else {
                    FOS_FILEMUSTEXIST
                }
            } else {
                FOS_PICKFOLDERS
            };
            dialog.SetOptions(
                dialog.GetOptions()?
                    | selection
                    | FOS_FORCEFILESYSTEM
                    | FOS_DONTADDTORECENT
                    | FOS_NOCHANGEDIR,
            )?;
            if let Err(e) = present(&dialog) {
                if e.code() == ERROR_CANCELLED.to_hresult() {
                    return Ok(Vec::new());
                }
                return Err(e);
            }
            let items = dialog.GetResults()?;
            let mut paths = Vec::new();
            for index in 0..items.GetCount()? {
                let text = items.GetItemAt(index)?.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = OsString::from_wide(text.as_wide());
                CoTaskMemFree(Some(text.0.cast()));
                paths.push(path.into());
            }
            Ok(paths)
        })();
        CoUninitialize();
        result
    }
}

#[cfg(feature = "new-document")]
pub use create::choose_file_or_new;

#[cfg(feature = "new-document")]
mod create {
    use super::*;
    use crate::DocumentChoice;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::core::{implement, ComObject, Interface, Ref, BOOL};

    const NEW: u32 = 1;

    /// Add a command to the single-file picker that returns no path.
    pub fn choose_file_or_new(
        title: &str,
        filter: (&str, &str),
        label: &str,
    ) -> Result<DocumentChoice> {
        let mut create = false;
        let paths = select(title, &[filter], false, |dialog| unsafe {
            let controls: IFileDialogCustomize = dialog.cast()?;
            controls.AddPushButton(NEW, &HSTRING::from(label))?;
            controls.MakeProminent(NEW)?;
            let events = ComObject::new(Commands::default());
            let cookie = dialog.Advise(&events.to_interface::<IFileDialogEvents>())?;
            let result = dialog.Show(None);
            dialog.Unadvise(cookie)?;
            create = events.get().activated.load(Ordering::Relaxed);
            result
        })?;
        Ok(match (create, one(paths)?) {
            (true, None) => DocumentChoice::New,
            (false, Some(path)) => DocumentChoice::Open(path),
            (false, None) => DocumentChoice::Cancel,
            (true, Some(_)) => return Err(windows::Win32::Foundation::E_UNEXPECTED.into()),
        })
    }

    #[implement(IFileDialogEvents, IFileDialogControlEvents)]
    #[derive(Default)]
    struct Commands {
        activated: AtomicBool,
    }

    impl IFileDialogControlEvents_Impl for Commands_Impl {
        fn OnButtonClicked(&self, controls: Ref<IFileDialogCustomize>, id: u32) -> Result<()> {
            if id == NEW {
                // Closing as cancelled keeps even a selected file out of GetResults.
                let dialog: IFileDialog = controls.ok()?.cast()?;
                unsafe { dialog.Close(ERROR_CANCELLED.to_hresult())? };
                self.activated.store(true, Ordering::Relaxed);
            }
            Ok(())
        }
        fn OnItemSelected(&self, _: Ref<IFileDialogCustomize>, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn OnCheckButtonToggled(
            &self,
            _: Ref<IFileDialogCustomize>,
            _: u32,
            _: BOOL,
        ) -> Result<()> {
            Ok(())
        }
        fn OnControlActivating(&self, _: Ref<IFileDialogCustomize>, _: u32) -> Result<()> {
            Ok(())
        }
    }

    impl IFileDialogEvents_Impl for Commands_Impl {
        fn OnFileOk(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnFolderChanging(&self, _: Ref<IFileDialog>, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn OnFolderChange(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnSelectionChange(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnShareViolation(
            &self,
            _: Ref<IFileDialog>,
            _: Ref<IShellItem>,
        ) -> Result<FDE_SHAREVIOLATION_RESPONSE> {
            Ok(FDESVR_DEFAULT)
        }
        fn OnTypeChange(&self, _: Ref<IFileDialog>) -> Result<()> {
            Ok(())
        }
        fn OnOverwrite(
            &self,
            _: Ref<IFileDialog>,
            _: Ref<IShellItem>,
        ) -> Result<FDE_OVERWRITE_RESPONSE> {
            Ok(FDEOR_DEFAULT)
        }
    }
}

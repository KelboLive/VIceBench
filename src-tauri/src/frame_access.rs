//! Whether Windows lets this account record frame times.
//!
//! PresentMon reads them from Windows itself, which only tells administrators
//! and the members of one group (Performance Log Users). An administrator's
//! programs aren't started as one unless asked to, so on most PCs it's refused
//! until the account is put in that group. Windows asks before that happens, and
//! it counts from the next sign-in.

use std::ffi::OsString;

use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_CANCELLED, ERROR_INSUFFICIENT_BUFFER, ERROR_MEMBER_IN_ALIAS, HANDLE,
            HLOCAL, LocalFree, WAIT_OBJECT_0,
        },
        NetworkManagement::NetManagement::{
            LOCALGROUP_MEMBERS_INFO_0, MAX_PREFERRED_LENGTH, NetApiBufferFree,
            NetLocalGroupAddMembers, NetLocalGroupGetMembers,
        },
        Security::{
            Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW},
            CheckTokenMembership, CreateWellKnownSid, EqualSid, GetTokenInformation,
            LookupAccountSidW, PSID, SECURITY_MAX_SID_SIZE, SID_NAME_USE, TOKEN_ELEVATION,
            TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser, WELL_KNOWN_SID_TYPE,
            WinBuiltinAdministratorsSid, WinBuiltinPerfLoggingUsersSid,
        },
        System::Threading::{
            GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
            PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject,
        },
        UI::{
            Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

/// What VIceBench is started with, as administrator, to do the one thing.
const ASKED: &str = "--allow-frame-times";
/// For the change itself. Windows' question comes before, and takes as long as
/// it takes.
const PATIENCE_MS: u32 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameAccess {
    Allowed,
    /// The account is in the group, but signed in before it was.
    AfterSigningIn,
    Refused,
}

/// Whether PresentMon gets to see frames when VIceBench starts it.
pub fn access() -> FrameAccess {
    if has(WinBuiltinAdministratorsSid) || has(WinBuiltinPerfLoggingUsersSid) {
        FrameAccess::Allowed
    } else if own_sid().is_ok_and(|sid| in_the_group(&sid)) {
        FrameAccess::AfterSigningIn
    } else {
        FrameAccess::Refused
    }
}

/// Puts this account in the group, after Windows has asked. Waits for the answer.
pub fn allow() -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| format!("Couldn't find VIceBench: {e}"))?;
    let program = HSTRING::from(program.as_os_str());
    let arguments = HSTRING::from(format!("{ASKED} {}", own_sid()?));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(arguments.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` says its own size, and the strings outlive the call.
    if let Err(e) = unsafe { ShellExecuteExW(&raw mut info) } {
        return Err(if e.code() == ERROR_CANCELLED.to_hresult() {
            "Windows wasn't allowed to make the change, so nothing changed.".to_string()
        } else {
            format!("Windows couldn't make the change: {e}")
        });
    }
    let mut code = 1u32;
    // SAFETY: the handle is ours, and closed once after its last use.
    let ended = unsafe {
        let ended = WaitForSingleObject(info.hProcess, PATIENCE_MS) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &raw mut code).is_ok();
        let _ = CloseHandle(info.hProcess);
        ended
    };
    match (ended, code) {
        (true, 0) => Ok(()),
        (true, code) => Err(format!("Windows refused the change (error {code}).")),
        (false, _) => Err("Windows didn't finish the change.".to_string()),
    }
}

/// The part that runs as administrator. `Some` with the exit code when that's
/// what VIceBench was started for.
pub fn asked_for(mut args: impl Iterator<Item = OsString>) -> Option<i32> {
    (args.next()? == ASKED).then(|| {
        let sid = args.next().unwrap_or_default();
        add_to_the_group(&sid.to_string_lossy()).map_or_else(|code| code as i32, |()| 0)
    })
}

/// An account or group by its number, in memory Windows gave.
struct Sid(PSID);
impl Sid {
    fn read(text: &str) -> Option<Self> {
        let mut sid = PSID::default();
        // SAFETY: the string is live, and `sid` is freed in `drop`.
        unsafe { ConvertStringSidToSidW(&HSTRING::from(text), &raw mut sid) }.ok()?;
        Some(Self(sid))
    }
}
impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: ConvertStringSidToSidW's memory, freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

fn well_known(which: WELL_KNOWN_SID_TYPE) -> Option<[u8; SECURITY_MAX_SID_SIZE as usize]> {
    let mut sid = [0u8; SECURITY_MAX_SID_SIZE as usize];
    let mut size = SECURITY_MAX_SID_SIZE;
    // SAFETY: the buffer is as large as `size` says, the largest there is.
    unsafe { CreateWellKnownSid(which, None, Some(psid(&mut sid)), &raw mut size) }.ok()?;
    Some(sid)
}

fn psid(sid: &mut [u8]) -> PSID {
    PSID(sid.as_mut_ptr().cast())
}

/// Whether VIceBench runs with this group's rights.
fn has(group: WELL_KNOWN_SID_TYPE) -> bool {
    let mut member = Default::default();
    well_known(group).is_some_and(|mut sid| {
        // SAFETY: a whole SID, and a live out-parameter.
        unsafe { CheckTokenMembership(None, psid(&mut sid), &raw mut member) }.is_ok()
    }) && member.as_bool()
}

/// The group's name, which is another one in every language of Windows.
fn group_name() -> Option<HSTRING> {
    let mut sid = well_known(WinBuiltinPerfLoggingUsersSid)?;
    let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
    let (mut name_size, mut domain_size) = (name.len() as u32, domain.len() as u32);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: the buffers are as large as their sizes say.
    unsafe {
        LookupAccountSidW(
            PCWSTR::null(),
            psid(&mut sid),
            Some(PWSTR(name.as_mut_ptr())),
            &raw mut name_size,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut domain_size,
            &raw mut kind,
        )
    }
    .ok()?;
    Some(HSTRING::from_wide(&name[..name_size as usize]))
}

fn in_the_group(account: &str) -> bool {
    let (Some(account), Some(group)) = (Sid::read(account), group_name()) else {
        return false;
    };
    let mut list: *mut u8 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: Windows allocates the list, which is read within `read` and freed
    // once after that.
    unsafe {
        let result = NetLocalGroupGetMembers(
            PCWSTR::null(),
            &group,
            0,
            &raw mut list,
            MAX_PREFERRED_LENGTH,
            &raw mut read,
            &raw mut total,
            None,
        );
        if result != 0 || list.is_null() {
            return false;
        }
        let members =
            std::slice::from_raw_parts(list.cast::<LOCALGROUP_MEMBERS_INFO_0>(), read as usize);
        let found = members
            .iter()
            .any(|member| EqualSid(member.lgrmi0_sid, account.0).is_ok());
        NetApiBufferFree(Some(list.cast()));
        found
    }
}

fn add_to_the_group(account: &str) -> Result<(), u32> {
    const BAD_ARGUMENT: u32 = 87;
    let account = Sid::read(account).ok_or(BAD_ARGUMENT)?;
    let group = group_name().ok_or(BAD_ARGUMENT)?;
    let member = LOCALGROUP_MEMBERS_INFO_0 {
        lgrmi0_sid: account.0,
    };
    // SAFETY: one member, of the kind level 0 says.
    let result = unsafe {
        NetLocalGroupAddMembers(PCWSTR::null(), &group, 0, (&raw const member).cast(), 1)
    };
    if result == 0 || result == ERROR_MEMBER_IN_ALIAS.0 {
        Ok(())
    } else {
        Err(result)
    }
}

struct Token(HANDLE);
impl Token {
    fn of(process: HANDLE) -> windows::core::Result<Self> {
        let mut token = HANDLE::default();
        // SAFETY: a live out-parameter. The handle is closed in `drop`.
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }?;
        Ok(Self(token))
    }
}
impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: opened in `of`, closed once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The number of the account VIceBench runs as. Its name could be another one's.
fn own_sid() -> Result<String, String> {
    let failed = |e: windows::core::Error| format!("Windows didn't say who's signed in: {e}");
    // SAFETY: the first call only asks for the size, and the second gets a buffer
    // of that size, aligned for what it holds. The text is freed once.
    unsafe {
        let token = Token::of(GetCurrentProcess()).map_err(failed)?;
        let mut size = 0u32;
        if let Err(e) = GetTokenInformation(token.0, TokenUser, None, 0, &raw mut size)
            && e.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult()
        {
            return Err(failed(e));
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &raw mut size,
        )
        .map_err(failed)?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &raw mut text).map_err(failed)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid.map_err(|e| e.to_string())
    }
}

/// Whether a program runs as administrator. Windows doesn't let one that doesn't
/// look closely at one that does, and that's an answer too. `None` when the
/// program isn't there.
pub fn runs_as_administrator(pid: u32) -> Option<bool> {
    // SAFETY: the handles are closed once, after their last use.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let answer = Token::of(process).map_or(true, |token| is_elevated(&token));
        let _ = CloseHandle(process);
        Some(answer)
    }
}

/// Whether VIceBench does.
pub fn is_administrator() -> bool {
    // SAFETY: a constant handle that needs no closing.
    Token::of(unsafe { GetCurrentProcess() }).is_ok_and(|token| is_elevated(&token))
}

fn is_elevated(token: &Token) -> bool {
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0u32;
    // SAFETY: the buffer is the size it says.
    unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut size,
        )
    }
    .is_ok()
        && elevation.TokenIsElevated != 0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn windows_knows_the_account_and_the_group() {
        let sid = own_sid().unwrap();
        assert!(sid.starts_with("S-1-"), "{sid}");
        assert!(Sid::read(&sid).is_some());
        assert!(!group_name().unwrap().is_empty());
        // Everyone isn't in it.
        assert!(!in_the_group("S-1-1-0"));
        assert!(!in_the_group("nobody"));
        assert_eq!(
            runs_as_administrator(std::process::id()),
            Some(is_administrator())
        );
        assert_eq!(runs_as_administrator(0), None);
        if is_administrator() {
            assert_eq!(access(), FrameAccess::Allowed);
        }
    }

    #[test]
    fn only_does_it_when_asked() {
        let args = |list: &[&str]| asked_for(list.iter().map(OsString::from));
        assert_eq!(args(&[]), None);
        assert_eq!(args(&["C:\\scenes\\a.vicescene"]), None);
        assert_eq!(args(&[ASKED]), Some(87));
        assert_eq!(args(&[ASKED, "not an account"]), Some(87));
    }
}

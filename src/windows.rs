//! Windows socket peer validation follows OpenAI codex-uds 0.167.0's policy:
//! kernel-reported peer PID, same user SID, neither process elevated.
use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle, RawSocket},
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{HANDLE, LocalFree},
    Networking::WinSock::*,
    Security::*,
    System::Threading::*,
};

fn token_user(token: HANDLE) -> io::Result<Vec<usize>> {
    let mut size = 0;
    unsafe {
        GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut size);
    }
    if size == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(buffer)
}
fn process_token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}
pub fn verify_peer(socket: RawSocket) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    let mut pid = 0u32;
    let mut returned = 0;
    if unsafe {
        WSAIoctl(
            socket as _,
            SIO_AF_UNIX_GETPEERPID,
            ptr::null(),
            0,
            ptr::addr_of_mut!(pid).cast(),
            4,
            &mut returned,
            ptr::null_mut(),
            None,
        )
    } == SOCKET_ERROR
    {
        return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
    }
    if pid == 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Peer PID unavailable",
        ));
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let peer = process_token(process.as_raw_handle())?;
    let current = process_token(unsafe { GetCurrentProcess() })?;
    let peer_user = token_user(peer.as_raw_handle())?;
    let current_user = token_user(current.as_raw_handle())?;
    let same = unsafe {
        EqualSid(
            (*(peer_user.as_ptr().cast::<TOKEN_USER>())).User.Sid,
            (*(current_user.as_ptr().cast::<TOKEN_USER>())).User.Sid,
        )
    } != 0;
    if !same {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Daemon belongs to another user",
        ));
    }
    for token in [&peer, &current] {
        let mut elevation: TOKEN_ELEVATION = unsafe { std::mem::zeroed() };
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                ptr::addr_of_mut!(elevation).cast(),
                std::mem::size_of_val(&elevation) as u32,
                &mut returned,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if elevation.TokenIsElevated != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Monitor and daemon must both run without elevation",
            ));
        }
    }
    Ok(())
}

pub fn private_directory(path: &Path) -> io::Result<()> {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::Security::Authorization::*;
    let token = process_token(unsafe { GetCurrentProcess() })?;
    let user = token_user(token.as_raw_handle())?;
    let mut sid_text = ptr::null_mut();
    if unsafe {
        ConvertSidToStringSidW(
            (*(user.as_ptr().cast::<TOKEN_USER>())).User.Sid,
            &mut sid_text,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut len = 0;
    unsafe {
        while *sid_text.add(len) != 0 {
            len += 1;
        }
    }
    let sid = unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(sid_text, len)) };
    unsafe {
        LocalFree(sid_text.cast());
    }
    let sddl: Vec<u16> = format!("D:P(A;OICI;FA;;;{sid})")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor = ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let path: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let ok = unsafe {
        SetFileSecurityW(
            path.as_ptr(),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor,
        )
    };
    let error = io::Error::last_os_error();
    unsafe {
        LocalFree(descriptor);
    }
    if ok == 0 {
        return Err(error);
    }
    Ok(())
}

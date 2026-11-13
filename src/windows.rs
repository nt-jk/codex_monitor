//! Windows에서 소켓 상대가 같은 사용자이며 양쪽 모두 비승격 프로세스인지 확인합니다.
//! unsafe는 Rust가 검사할 수 없는 Win32 API/포인터 경계에서만 사용하며 OS 조회 오류는 반환합니다.

//! Windows socket peer validation follows OpenAI codex-uds 0.167.0's policy:
//! kernel-reported peer PID, same user SID, neither process elevated.
use std::{
    io,
    os::windows::io::{FromRawHandle, OwnedHandle, RawSocket},
    ptr,
};
use windows_sys::Win32::{
    Foundation::HANDLE, Networking::WinSock::*, Security::*, System::Threading::*,
};

/// Windows 토큰에서 사용자 SID가 들어 있는 TOKEN_USER 버퍼를 읽습니다.
/// 먼저 필요한 바이트 수를 묻고, 포인터 정렬을 위해 `Vec<usize>`로 메모리를 확보합니다.
fn token_user(token: HANDLE) -> io::Result<Vec<usize>> {
    let mut size = 0;
    unsafe {
        GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut size);
    }
    if size == 0 {
        return Err(io::Error::last_os_error());
    }
    // Win32가 요구한 크기를 포인터 정렬 단위로 올림해 구조체와 SID가 들어갈 버퍼를 확보합니다.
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
/// 프로세스의 접근 토큰을 조회 권한만으로 엽니다.
/// OwnedHandle이 핸들의 소유권을 맡아 스코프 종료 때 자동으로 닫습니다.
fn process_token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: 성공한 OpenProcessToken의 소유 핸들을 한 번만 OwnedHandle로 넘깁니다.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}
/// 커널이 알려 준 소켓 상대 PID의 사용자 SID를 현재 프로세스와 비교합니다.
/// 서로 다른 사용자이거나 어느 쪽이든 관리자 승격 상태이면 연결을 거부합니다.
/// 프로세스/토큰 조회만 수행하며 상대 프로세스를 종료하거나 권한을 바꾸지 않습니다.
pub fn verify_peer(socket: RawSocket) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    // 서버 메시지의 주장 대신 커널에 연결 상대 PID를 묻습니다. Thread ID와 혼동하지 않습니다.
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
    // GetCurrentProcess의 특수 핸들은 닫지 않습니다. 조회용 토큰은 새 핸들을 받아 소유합니다.
    let current = process_token(unsafe { GetCurrentProcess() })?;
    let peer_user = token_user(peer.as_raw_handle())?;
    let current_user = token_user(current.as_raw_handle())?;
    // SAFETY: GetTokenInformation이 채운 정렬된 두 버퍼가 비교가 끝날 때까지 살아 있습니다.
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
    // 상대뿐 아니라 모니터 자신도 검사해 양쪽 모두 비관리자 실행인 연결만 허용합니다.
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

# macOS POSIX · C ABI 조사 (`kestrel-sys` M1)

- 확인 날짜: 2026-12-19
- 대상 환경: macOS 27.2.1 (`sw_vers`), MacOSX.sdk 27.2 (`SDKSettings.json`), Apple Silicon `arm64` (`uname -m`), `rustc 1.97.1` (Rust 2024 에디션), `Apple clang 21.0.0` (`-arch arm64 -mmacosx-version-min=14.2`). Kestrel 최소 대상은 macOS 14.2 이상 Apple Silicon이다.
- 결정: API와 범위는 `docs/spec/kestrel-sys.md`가 정한다. cdhash(5.3)는 M5(데몬 신원 확인)에서 Security 프레임워크로 만든다.
- 표기 규약: 헤더·라이브러리 경로는 `xcrun --show-sdk-path` 기준 상대 경로다. 외부 crate·`build.rs`·proc-macro 없이 `std`와 `unsafe extern "C"`·`#[link(...)]`만 쓰는 것을 전제한다.

## 0. 공통 macOS `arm64` C ABI 규약

### 0.1 `errno` 접근과 심볼 이름 규칙

- **`errno` 접근**: macOS의 `errno`는 전역 변수가 아니라 스레드별 `int *`를 돌려주는 함수 `__error()`의 역참조 매크로다(`usr/include/sys/errno.h:80-81`, `usr/lib/system/libsystem_kernel.tbd:29`).
- **`arm64` 심볼 접미사 없음**: `usr/include/sys/cdefs.h:635-647`에서 `arm64`는 `__DARWIN_ONLY_64_BIT_INO_T=1`, `__DARWIN_ONLY_UNIX_CONFORMANCE=1`, `__DARWIN_ONLY_VERS_1050=1`이므로 `__DARWIN_ALIAS`, `__DARWIN_ALIAS_C`, `__DARWIN_INODE64`, `__DARWIN_ALIAS_I`, `__DARWIN_1050`이 모두 빈 접미사로 펼쳐진다(`usr/include/sys/cdefs.h:702-753`). `nm -u` 실측 결과 `arm64`에서는 `_fstatat`, `_fdopendir`, `_readdir`, `_waitpid`, `_openat`, `_fcntl` 모두 접미사 없이 링크된다. 반면 `x86_64` 오브젝트(`clang -c -arch x86_64 -mmacosx-version-min=14.2`, `nm -u`)에서는 `_fstatat$INODE64`, `_fdopendir$INODE64`, `_readdir$INODE64`로 이름이 바뀐다.
- **`arm64` 가변 인자(`...`) 호출 규약**: Apple Silicon `arm64`에서 C 가변 인자 함수(`fcntl`, `openat`)의 가변 인자는 레지스터(`x2`·`x3`)가 아니라 **스택(`[sp]`)**으로 전달된다. `clang -S -O2 -arch arm64 -mmacosx-version-min=14.2` 실측 결과 `fcntl(fd, F_SETFD, FD_CLOEXEC)`은 `mov w8, #1; str x8, [sp]; mov w1, #2; bl _fcntl`, `fcntl(fd, F_GETPATH, buf)`는 `str x1, [sp]; mov w1, #50; bl _fcntl`, `openat(dirfd, path, flags, (mode_t)0600)`은 `mov w8, #384; str x8, [sp]; ... bl _openat`을 생성했다. Rust `unsafe extern "C"`에서 `fcntl`·`openat`을 고정 인자로 선언하면 스택의 미초기화 값을 읽어 즉시 UB가 된다. 반드시 `...` 가변 인자로 선언하고 `mode_t`(`u16`)는 C 기본 정수 승격에 맞춰 `c_uint`(또는 `c_int`)로 넘겨야 한다.

### 0.2 기본 스칼라·불투명 타입 크기 (`arm64` 실측)

`clang -Wall -Wextra -Werror -arch arm64 -mmacosx-version-min=14.2`의 `sizeof`/`_Alignof` 실측 및 `usr/include/sys/_types.h:56-77`, `usr/include/arm/_types.h:27-118`, `usr/include/spawn.h:51-52`:

| C 타입 | 크기(B) | 정렬(B) | Rust 매핑 | 출처 |
|---|---|---|---|---|
| `pid_t` | 4 | 4 | `i32` | `usr/include/sys/_types.h:72` |
| `uid_t` / `gid_t` | 4 | 4 | `u32` | `usr/include/sys/_types.h:61,75` |
| `mode_t` | 2 | 2 | `u16` | `usr/include/sys/_types.h:70` |
| `sigset_t` | 4 | 4 | `u32` | `usr/include/sys/_types.h:73` |
| `socklen_t` | 4 | 4 | `u32` | `usr/include/arm/_types.h:116` |
| `sa_family_t` | 1 | 1 | `u8` | `usr/include/sys/_types/_sa_family_t.h:31` |
| `clockid_t` | 4 | 4 | `u32` (`c_int` 호환) | `usr/include/_time.h:156-175` |
| `time_t` | 8 | 8 | `i64` (`c_long`) | `usr/include/arm/_types.h:118` |
| `dev_t` | 4 | 4 | `i32` | `usr/include/sys/_types.h:58` |
| `ino_t` (`ino64_t`) | 8 | 8 | `u64` | `usr/include/sys/_types.h:63-65` |
| `nlink_t` | 2 | 2 | `u16` | `usr/include/sys/_types/_nlink_t.h` |
| `off_t` | 8 | 8 | `i64` | `usr/include/sys/_types.h:71` |
| `blkcnt_t` / `blksize_t` | 8 / 4 | 8 / 4 | `i64` / `i32` | `usr/include/sys/_types.h:56-57` |
| `posix_spawnattr_t` | 8 | 8 | `*mut c_void` | `usr/include/spawn.h:51` |
| `posix_spawn_file_actions_t` | 8 | 8 | `*mut c_void` | `usr/include/spawn.h:52` |
| `OSStatus` / `SecCSFlags` | 4 / 4 | 4 / 4 | `i32` / `u32` | `Security.framework/Headers/CSCommon.h:248` |

## 1. 프로세스

### 1.1 `posix_spawn` · 파일 동작 · 속성

**반환값·errno 규약(주의)**: `posix_spawn`과 `posix_spawn_file_actions_*`·`posix_spawnattr_*` 계열은 일반 시스템 호출과 달리 실패 시 `-1`을 돌려주고 `errno`를 설정하는 것이 아니라, **성공 시 `0`, 실패 시 양수 `errno` 값을 함수 반환값으로 직접 돌려준다**(`man 2 posix_spawn`, `man 3 posix_spawnattr_setflags`, `man 3 posix_spawn_file_actions_addopen`). 실패 시 `*pid` 값은 미정이다.

| 함수 | 원형(헤더:줄) | 비고 |
|---|---|---|
| `posix_spawn` | `int posix_spawn(pid_t *, const char *, const posix_spawn_file_actions_t *, const posix_spawnattr_t *, char *const [], char *const [])` (`usr/include/spawn.h:60-64`) | 절대 경로 실행(SEC-3). `posix_spawnp`는 `PATH` 탐색을 하므로 쓰지 않는다 |
| `posix_spawn_file_actions_init` / `destroy` | `int posix_spawn_file_actions_init(posix_spawn_file_actions_t *)` (`usr/include/spawn.h:89,87`) | 힙 할당 후 반드시 `destroy` 호출. 반환값은 0 또는 `ENOMEM`/`EINVAL` |
| `posix_spawn_file_actions_addopen` | `int posix_spawn_file_actions_addopen(posix_spawn_file_actions_t *, int, const char *, int, mode_t)` (`usr/include/spawn.h:83-85`) | `path`는 내부 복사됨. `mode_t`는 고정 인자(`u16`) |
| `posix_spawn_file_actions_adddup2` | `int posix_spawn_file_actions_adddup2(posix_spawn_file_actions_t *, int, int)` (`usr/include/spawn.h:80-81`) | 자식에서 `dup2(fildes, newfildes)` 수행 |
| `posix_spawn_file_actions_addclose` | `int posix_spawn_file_actions_addclose(posix_spawn_file_actions_t *, int)` (`usr/include/spawn.h:78`) | 자식에서 `close(fildes)` 수행 |
| `posix_spawn_file_actions_addinherit_np` | `int posix_spawn_file_actions_addinherit_np(posix_spawn_file_actions_t *, int)` (`usr/include/spawn.h:181-182`) | macOS 10.7+. `POSIX_SPAWN_CLOEXEC_DEFAULT` 아래에서 지정 fd의 `FD_CLOEXEC`을 지우고 상속 |
| `posix_spawn_file_actions_addchdir_np` | `int posix_spawn_file_actions_addchdir_np(posix_spawn_file_actions_t *, const char *)` (`usr/include/spawn.h:184-185`) | macOS 10.15~26.0. **표준 `addchdir`는 macOS 26.0+ 전용(`spawn.h:72-73`)이므로 macOS 14.2+ 대상에서는 반드시 `_np`를 쓴다**(`addfchdir_np`도 동일, `spawn.h:187-188`) |
| `posix_spawnattr_init` / `destroy` | `int posix_spawnattr_init(posix_spawnattr_t *)` (`usr/include/spawn.h:105,91`) | 힙 할당 후 반드시 `destroy` 호출 |
| `posix_spawnattr_setflags` / `getflags` | `int posix_spawnattr_setflags(posix_spawnattr_t *, short)` (`usr/include/spawn.h:110,96-97`) | 플래그 인자 타입은 `short`(`i16`) |
| `posix_spawnattr_setpgroup` | `int posix_spawnattr_setpgroup(posix_spawnattr_t *, pid_t)` (`usr/include/spawn.h:112`) | `pgroup = 0` + `POSIX_SPAWN_SETPGROUP`이면 자식 PID를 새 프로세스 그룹 ID로 설정 |
| `posix_spawnattr_setsigmask` | `int posix_spawnattr_setsigmask(posix_spawnattr_t *, const sigset_t *)` (`usr/include/spawn.h:114-115`) | `POSIX_SPAWN_SETSIGMASK`와 함께 자식의 초기 시그널 마스크 지정 |
| `posix_spawnattr_setsigdefault` | `int posix_spawnattr_setsigdefault(posix_spawnattr_t *, const sigset_t *)` (`usr/include/spawn.h:107-108`) | `POSIX_SPAWN_SETSIGDEF`와 함께 부모에서 무시(`SIG_IGN`)·포착된 시그널을 `SIG_DFL`로 복원 |

- **주요 `posix_spawnattr` 플래그** (`usr/include/sys/spawn.h:45-62`, 실측 일치):
  - `POSIX_SPAWN_RESETIDS = 0x0001`
  - `POSIX_SPAWN_SETPGROUP = 0x0002`
  - `POSIX_SPAWN_SETSIGDEF = 0x0004`
  - `POSIX_SPAWN_SETSIGMASK = 0x0008`
  - `POSIX_SPAWN_SETEXEC = 0x0040` (Darwin 확장)
  - `POSIX_SPAWN_START_SUSPENDED = 0x0080` (Darwin 확장)
  - `POSIX_SPAWN_SETSID = 0x0400` (Darwin 확장)
  - `POSIX_SPAWN_CLOEXEC_DEFAULT = 0x4000` (Darwin 확장): 파일 동작에 명시된 fd 외의 모든 기존 fd를 자식에서 자동 닫는다.
- **`sigset_t` 조작 주의**: `sigemptyset`, `sigfillset`, `sigaddset`은 `usr/include/signal.h:125-129`에서 매크로로 정의되며 `sigset_t`는 `u32` 비트마스크(`1u32 << (signo - 1)`, `1 <= signo <= 32`)다. Rust에서는 FFI 함수 호출 없이 `0u32`(빈 집합), `!0u32`(전체 집합), `mask |= 1u32 << (sig - 1)`로 직접 구성하면 안전하고 인라인 비용이 없다.
- **파이프 생성 주의**: `pipe2`와 `dup3`은 `usr/include/sys/unistd.h:216-220`에서 **macOS 27.0+ 전용**이다. macOS 14.2+ 대상에서는 `pipe(fds)` 뒤 `fcntl(fd, F_SETFD, FD_CLOEXEC)`을 설정하고 `POSIX_SPAWN_CLOEXEC_DEFAULT`로 레이스 창을 닫는다.

### 1.2 `waitpid` · `kill` · `killpg`

| 함수 | 원형(헤더:줄) | 반환값·errno 규약 |
|---|---|---|
| `waitpid` | `pid_t waitpid(pid_t pid, int *stat_loc, int options)` (`usr/include/sys/wait.h:247`) | 상태가 바뀐 자식 PID 반환, `WNOHANG`에서 변화 없으면 `0`, 실패 시 `-1` + `errno`(`ECHILD=10`, `EINTR=4`, `EINVAL=22`). `EINTR` 시 재시도 필요 |
| `kill` | `int kill(pid_t pid, int sig)` (`usr/include/signal.h:83`) | 성공 `0`, 실패 `-1` + `errno`(`ESRCH=3`, `EPERM=1`, `EINVAL=22`). `sig=0`은 존재·권한 확인 |
| `killpg` | `int killpg(pid_t pgrp, int sig)` (`usr/include/signal.h:84`) | 성공 `0`, 실패 `-1` + `errno`(`ESRCH=3`, `EPERM=1`, `EINVAL=22`). `pgrp`는 양수 프로세스 그룹 ID(`pgrp <= 1`은 금지·주의) |

- **`waitpid` 옵션과 상태 비트 해석** (`usr/include/sys/wait.h:121-156`, 실측 일치):
  - 옵션: `WNOHANG = 0x1`, `WUNTRACED = 0x2`, `WCONTINUED = 0x10`.
  - `_WSTOPPED = 0x7f (127)`, `WCOREFLAG = 0x80 (128)`, `low7 = status & 0x7f`:
    - `WIFEXITED`: `low7 == 0` → `WEXITSTATUS`: `(status >> 8) & 0xff`
    - `WIFSIGNALED`: `low7 != 0 && low7 != 0x7f` → `WTERMSIG`: `low7`, `WCOREDUMP`: `(status & 0x80) != 0`
    - `WIFSTOPPED`: `low7 == 0x7f && ((status >> 8) & 0xff) != 0x13` → `WSTOPSIG`: `(status >> 8) & 0xff`
    - `WIFCONTINUED`: `low7 == 0x7f && ((status >> 8) & 0xff) == 0x13`
- **주요 시그널 번호** (`usr/include/sys/signal.h:84-108`, 실측 일치): `SIGHUP=1`, `SIGINT=2`, `SIGQUIT=3`, `SIGKILL=9`, `SIGPIPE=13`, `SIGTERM=15`, `SIGSTOP=17`, `SIGCONT=19`, `SIGCHLD=20`.
- **`struct sigaction`** (`usr/include/sys/signal.h:287-291`, 실측): 크기 **16B**, 정렬 8B — `__sigaction_u` off 0 (8B), `sa_mask` off 8 (4B), `sa_flags` off 12 (4B).

### 1.3 빈 환경 + 허용 변수로 띄우는 방법

- `posix_spawn`의 `envp`는 NUL 종료 C 문자열 `"KEY=VALUE\0"` 포인터들의 `NULL` 종료 배열(`*const *mut c_char`)이다(`man 2 posix_spawn`).
- **빈 환경**: `[core::ptr::null_mut()]`을 넘긴다. `runtime_probe` 실측에서 `envp = { NULL }`로 `/usr/bin/env`를 띄운 결과 출력 0바이트(완전 빈 환경)를 확인했다. `envp = NULL`도 macOS 27.2.1에서는 `rc=0`으로 동작했으나 POSIX 미정의이므로 반드시 `NULL` 1원소 배열을 넘긴다.
- **허용 변수만 전달**: `KEY`에 `'='`·`'\0'` 금지, `VALUE`에 `'\0'` 금지, 허용 목록에 있는 변수(`PATH`, `HOME`, `LANG`, `TMPDIR` 등)만 `"KEY=VALUE\0"`으로 조립해 마지막에 `NULL`을 붙인다. `runtime_probe` 실측에서 `{ "KESTREL_ALLOW=ok", NULL }` 전달 시 `/usr/bin/env` 출력이 정확히 `KESTREL_ALLOW=ok\n`뿐임을 확인했다.
- **fd·시그널·프로세스 그룹 정리 조합**: `POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETPGROUP | POSIX_SPAWN_SETSIGMASK | POSIX_SPAWN_SETSIGDEF`를 걸고 `setpgroup(0)`(자식 고유 그룹), `setsigmask(0)`(마스크 해제), `setsigdefault`(특히 `SIGPIPE`·`SIGTERM` 등 부모가 무시했을 시그널 복원), `addchdir_np`(작업 폴더), `addopen`/`adddup2`/`addinherit_np`(0·1·2 및 명시적 통신 파이프만)를 적용한다. 실측에서 `POSIX_SPAWN_CLOEXEC_DEFAULT` + `addinherit_np`는 지정 파이프만 열고 비지정 파이프를 닫았으며, `killpg(child_pid, SIGTERM)`이 새 그룹 자식을 `WTERMSIG=15`로 종료했다.

## 2. 소켓 · 잠금

### 2.1 Unix 도메인 소켓과 `sockaddr_un`

| 함수 | 원형(헤더:줄) | 반환값·errno 규약 |
|---|---|---|
| `socket` | `int socket(int domain, int type, int protocol)` (`usr/include/sys/socket.h:731`) | 성공 시 fd(`>=0`), 실패 시 `-1` + `errno`(`EMFILE=24`, `ENOMEM=12`, `EAFNOSUPPORT=47`). 생성 직후 `fcntl(fd, F_SETFD, FD_CLOEXEC)` 필요(macOS에는 `SOCK_CLOEXEC` 없음) |
| `bind` | `int bind(int socket, const struct sockaddr *address, socklen_t address_len)` (`usr/include/sys/socket.h:712`) | 성공 `0`, 실패 `-1` + `errno`(`EADDRINUSE=48`, `EACCES=13`, `ENOENT=2`, `ENAMETOOLONG=63`, `EINVAL=22`). 소켓 닫힘 시 파일이 자동 삭제되지 않으므로 `unlink` 필요(`man 4 unix`) |
| `listen` | `int listen(int socket, int backlog)` (`usr/include/sys/socket.h:719`) | 성공 `0`, 실패 `-1` + `errno`(`EBADF=9`, `ENOTSOCK=38`, `EOPNOTSUPP=102`). `SOMAXCONN = 128`(`sys/socket.h:556`) |
| `accept` | `int accept(int socket, struct sockaddr *address, socklen_t *address_len)` (`usr/include/sys/socket.h:710`) | 성공 시 새 fd(`>=0`), 실패 `-1` + `errno`(`EAGAIN=35`, `EINTR=4`, `EMFILE=24`, `ECONNABORTED=53`). 반환 fd에도 `FD_CLOEXEC`과 `SO_NOSIGPIPE` 설정 필요 |
| `connect` | `int connect(int socket, const struct sockaddr *address, socklen_t address_len)` (`usr/include/sys/socket.h:713`) | 성공 `0`, 실패 `-1` + `errno`(`ECONNREFUSED=61`, `ENOENT=2`, `EACCES=13`, `EPERM=1`, `EINTR=4`) |
| `getsockopt` | `int getsockopt(int socket, int level, int option_name, void *option_value, socklen_t *option_len)` (`usr/include/sys/socket.h:718`) | 성공 `0`(`*option_len`에 실제 기록 길이), 실패 `-1` + `errno`(`ENOPROTOOPT=42`, `ENOTCONN=57`, `EINVAL=22`) |

- **상수** (`usr/include/sys/socket.h:111-112,169,356,363,556,690-692`, `usr/include/sys/un.h:85-93`, 실측 일치):
  - `AF_UNIX = 1` (`PF_UNIX = 1`), `SOCK_STREAM = 1`, `SOCK_DGRAM = 2`
  - `SOL_SOCKET = 0xffff`, `SO_NOSIGPIPE = 0x1022` (`setsockopt`로 `int 1`을 주면 끊긴 소켓 쓰기 시 `SIGPIPE` 대신 `EPIPE=32` 반환)
  - `SHUT_RD = 0`, `SHUT_WR = 1`, `SHUT_RDWR = 2`, `SOMAXCONN = 128`
  - `SOL_LOCAL = 0`, `LOCAL_PEERCRED = 0x001`, `LOCAL_PEERPID = 0x002`, `LOCAL_PEEREPID = 0x003`, `LOCAL_PEERUUID = 0x004`, `LOCAL_PEEREUUID = 0x005`, `LOCAL_PEERTOKEN = 0x006`
- **`struct sockaddr_un` 실측 레이아웃** (`usr/include/sys/un.h:76-80`):
  - 전체 크기 **106B**, 정렬 **1B**
  - `sun_len`: off **0**, 1B (`u8`) — `SUN_LEN(su) = 2 + strlen(sun_path)` (`usr/include/sys/un.h:101-102`)
  - `sun_family`: off **1**, 1B (`sa_family_t = u8`, `AF_UNIX = 1`)
  - `sun_path`: off **2**, **104B** (`[u8; 104]`)
  - **경로 길이 한도**: NUL 종단 포함 104바이트이므로 **최대 103바이트**(UTF-8 바이트 수). 초과 시 자르지 말고 오류를 반환해야 한다. `bind`/`connect` 전 구조체를 0으로 초기화하고 `sun_len`을 설정한다.

### 2.2 상대 신원 조회 (`LOCAL_PEERTOKEN` · `LOCAL_PEERPID` · `getpeereid`)

| 항목 | 호출 규약(헤더:줄) | 출력 타입·크기 | 비고 |
|---|---|---|---|
| `LOCAL_PEERTOKEN` | `getsockopt(fd, SOL_LOCAL, LOCAL_PEERTOKEN, &tok, &len)` (`usr/include/sys/un.h:85,93`) | `audit_token_t` (**32B**, align 4, `val: [u32; 8]`, `usr/include/mach/message.h:506-508`) | 연결(`connect`) 시점의 상대 프로세스 감사 토큰(PID·pidversion·euid 등 포함). `len == 32` 확인 필수 |
| `LOCAL_PEERPID` | `getsockopt(fd, SOL_LOCAL, LOCAL_PEERPID, &pid, &len)` (`usr/include/sys/un.h:85,89`) | `pid_t` (**4B**, `i32`) | 상대 PID. 단독 사용 시 PID 재사용에 취약하므로 `LOCAL_PEERTOKEN`의 `audit_token_to_pid`와 대조 |
| `getpeereid` | `int getpeereid(int fildes, uid_t *euid, gid_t *egid)` (`usr/include/unistd.h:673`) | `uid_t`(4B), `gid_t`(4B) | 성공 `0`, 실패 `-1` + `errno`(`EBADF`, `ENOTSOCK`, `ENOTCONN`, `EINVAL`). 내부적으로 `LOCAL_PEERCRED` 사용(`man 3 getpeereid`) |

- **실측 확인**: `socketpair(AF_UNIX, SOCK_STREAM, 0, sv)`에서 `LOCAL_PEERPID`(`rc=0`), `LOCAL_PEERTOKEN`(`rc=0, len=32`), `getpeereid`(`rc=0`) 모두 성공했다. (별도 프로세스 간 `connect`는 샌드박스에서 `EPERM=1`로 차단되어 미검증 항목에 기재한다.)

### 2.3 `flock` · `fcntl`

| 함수 | 원형(헤더:줄) | 반환값·errno 규약 |
|---|---|---|
| `flock` | `int flock(int fd, int operation)` (`usr/include/sys/fcntl.h:635`, `<sys/file.h>` 경유 포함) | 성공 `0`, 실패 `-1` + `errno`(`EWOULDBLOCK=EAGAIN=35`, `EBADF=9`, `EINVAL=22`, `ENOTSUP=45`, `EINTR=4`) |
| `fcntl` | `int fcntl(int fd, int cmd, ...)` (`usr/include/sys/fcntl.h:624`) | 명령별 반환값(성공 `>=0`), 실패 `-1` + `errno`(`EBADF=9`, `EINVAL=22`, `EMFILE=24`). **반드시 가변 인자(`...`)로 선언(0.1절)** |

- **`flock` 상수와 의미** (`usr/include/sys/fcntl.h:505-508`, `man 2 flock`):
  - `LOCK_SH = 0x01`, `LOCK_EX = 0x02`, `LOCK_NB = 0x04`, `LOCK_UN = 0x08`.
  - **열린 파일 설명(open file description) 단위 잠금**: 같은 프로세스라도 독립적으로 `open`한 두 fd는 서로 `LOCK_EX | LOCK_NB` 충돌(`EWOULDBLOCK = 35`)을 일으키지만, `dup`·`fork`로 복제한 fd는 같은 잠금을 공유한다(`runtime_probe` 실측 확인). 데몬 이중 기동 방지에 적합하며, 잠금 fd는 반드시 `O_CLOEXEC`을 걸어 자식에 상속되지 않게 해야 한다(자식이 `LOCK_UN`하거나 fd를 유지하면 잠금이 풀리거나 남는다).
- **`fcntl` 명령과 상수** (`usr/include/sys/fcntl.h:234-260,350,360`, 실측 일치):
  - `F_DUPFD = 0`, `F_GETFD = 1`, `F_SETFD = 2`, `F_GETFL = 3`, `F_SETFL = 4`, `F_DUPFD_CLOEXEC = 67` (`0x43`), `F_GETPATH = 50` (`0x32`), `F_GETPATH_NOFIRMLINK = 102` (`0x66`), `F_FULLFSYNC = 51` (`0x33`), `F_SETNOSIGPIPE = 73` (`0x49`).
  - `FD_CLOEXEC = 1`.
  - `F_GETPATH`: 인자로 크기 `MAXPATHLEN`(**1024B**, `usr/include/sys/param.h:196`, `usr/include/sys/syslimits.h:99`) 이상의 `char *` 버퍼를 넘긴다(`man 2 fcntl`). 성공 시 `0`을 반환하고 NUL 종료 경로를 채운다(`runtime_probe` 실측 확인). 하드 링크가 여러 개이거나 삭제된 파일의 경로는 커널 캐시 기준 하나를 돌려주므로 보안 경계 판정 근거로 쓰지 않고 진단·표시용으로만 쓴다.

## 3. 시간

| 함수 | 원형(헤더:줄) | 반환값·errno 규약 |
|---|---|---|
| `clock_gettime` | `int clock_gettime(clockid_t clock_id, struct timespec *tp)` (`usr/include/_time.h:181`) | 성공 `0`, 실패 `-1` + `errno`(`EINVAL=22`, `EFAULT=14`). macOS 10.12+ |
| `localtime_r` | `struct tm *localtime_r(const time_t *clock, struct tm *result)` (`usr/include/_time.h:131`) | 성공 시 `result` 포인터, 실패 시 `NULL` + `errno`(`EOVERFLOW=84` 등) |

- **시계 ID 상수와 절전 동작** (`usr/include/_time.h:156-175`, `man 3 clock_gettime`, 실측 일치):
  - `CLOCK_REALTIME = 0`: 유닉스 에포크 기준 벽시계 시각(NTP·수동 변경으로 뒤로 뛸 수 있음).
  - `CLOCK_MONOTONIC = 6`: 단조 증가, 시스템 절전 중에도 증가(주파수 보정 포함).
  - `CLOCK_MONOTONIC_RAW = 4`: 단조 증가, 주파수·시각 보정 무영향, **시스템 절전 중에도 증가**. 타임아웃·만료 기한 측정에 적합.
  - `CLOCK_UPTIME_RAW = 8`: 단조 증가, 주파수·시각 보정 무영향, **시스템 절전 중에는 멈춤**(`mach_absolute_time`과 동일). 활성 경과 시간 측정에 적합.
- **`struct timespec` 실측 레이아웃** (`usr/include/sys/_types/_timespec.h:33-37`):
  - 전체 크기 **16B**, 정렬 **8B** — `tv_sec`: off **0** (8B, `i64`), `tv_nsec`: off **8** (8B, `i64`).
- **`struct tm` 실측 레이아웃** (`usr/include/_time.h:78-92`):
  - 전체 크기 **56B**, 정렬 **8B** (주의: `man 3 localtime_r` 본문 예시는 `tm_zone`과 `tm_gmtoff` 순서를 거꾸로 적었으나, 실제 헤더·실측 오프셋은 `tm_gmtoff`가 먼저다):

| 필드 | 오프셋(B) | 크기(B) | C 타입 | 의미 |
|---|---|---|---|---|
| `tm_sec` | 0 | 4 | `int` | 초 (0~60) |
| `tm_min` | 4 | 4 | `int` | 분 (0~59) |
| `tm_hour` | 8 | 4 | `int` | 시 (0~23) |
| `tm_mday` | 12 | 4 | `int` | 일 (1~31) |
| `tm_mon` | 16 | 4 | `int` | 월 (0~11) |
| `tm_year` | 20 | 4 | `int` | 연도 - 1900 |
| `tm_wday` | 24 | 4 | `int` | 요일 (일=0..6) |
| `tm_yday` | 28 | 4 | `int` | 연중 일수 (0~365) |
| `tm_isdst` | 32 | 4 | `int` | 서머타임 여부 (뒤에 4B 패딩: 36..40) |
| `tm_gmtoff` | 40 | 8 | `long` | UTC 대비 오프셋(초, 동쪽이 양수; KST 실측 `+32400`) |
| `tm_zone` | 48 | 8 | `char *` | 시간대 약칭 문자열 포인터 |

- **`tm_zone` 수명 주의**: `man 3 localtime_r` BUGS 절에 따라 `tm_zone`은 정적 버퍼를 가리키며 이후 호출·`tzset`으로 덮어씌워질 수 있다. Rust에서는 숫자 필드(`tm_year`..`tm_gmtoff`)만 복사하고 `tm_zone` 포인터를 보관하지 않는다.

## 4. 경로 · 디렉터리

### 4.1 `openat` · `fstatat` · `renameat` · `renameatx_np` · `unlinkat` · `mkdirat`

| 함수 | 원형(헤더:줄) | 반환값·errno 규약 |
|---|---|---|
| `openat` | `int openat(int fd, const char *path, int oflag, ...)` (`usr/include/sys/fcntl.h:621`) | 성공 시 fd(`>=0`), 실패 `-1` + `errno`(`ENOENT=2`, `EEXIST=17`, `ELOOP=62`, `ENOTDIR=20`, `EISDIR=21`, `EACCES=13`, `EBADF=9`, `EMFILE=24`). **반드시 가변 인자(`...`) 선언, `O_CREAT` 시 4번째 인자를 `c_uint`(`mode_t` 승격)로 전달(0.1절)** |
| `fstatat` | `int fstatat(int fd, const char *path, struct stat *buf, int flag)` (`usr/include/sys/stat.h:393`) | 성공 `0`, 실패 `-1` + `errno`(`ENOENT`, `ENOTDIR`, `EACCES`, `EBADF`, `ELOOP`). `arm64`에서 심볼명 `_fstatat` |
| `renameat` | `int renameat(int fromfd, const char *from, int tofd, const char *to)` (`usr/include/sys/stdio.h:48`) | 성공 `0`, 실패 `-1` + `errno`(`ENOENT`, `EXDEV=18`, `ENOTEMPTY=66`, `EISDIR`, `ENOTDIR`, `EACCES`). 대상이 있으면 원자적으로 덮어씀 |
| `renameatx_np` | `int renameatx_np(int fromfd, const char *from, int tofd, const char *to, unsigned int flags)` (`usr/include/sys/stdio.h:53`) | macOS 10.12+. 성공 `0`, 실패 `-1` + `errno`. `RENAME_EXCL` 시 대상이 이미 있으면 `EEXIST=17`(APFS 실측 확인), 미지원 파일시스템은 `ENOTSUP=45`(`man 2 rename`) |
| `unlinkat` | `int unlinkat(int dfd, const char *path, int flag)` (`usr/include/sys/unistd.h:214`) | 성공 `0`, 실패 `-1` + `errno`(`ENOENT`, `EISDIR`/`EPERM`, `ENOTEMPTY=66`, `EBADF`). 디렉터리 삭제 시 `AT_REMOVEDIR` |
| `mkdirat` | `int mkdirat(int fd, const char *path, mode_t mode)` (`usr/include/sys/stat.h:394`) | 성공 `0`, 실패 `-1` + `errno`(`EEXIST=17`, `ENOENT`, `ENOTDIR`, `EACCES`). `mode_t`는 고정 인자(`u16`) |

- **플래그 상수** (`usr/include/sys/fcntl.h:96-188`, `usr/include/sys/stdio.h:35-40`, 실측 일치):
  - `openat`: `O_RDONLY = 0x0`, `O_WRONLY = 0x1`, `O_RDWR = 0x2`, `O_NONBLOCK = 0x4`, `O_APPEND = 0x8`, `O_NOFOLLOW = 0x100`, `O_CREAT = 0x200`, `O_TRUNC = 0x400`, `O_EXCL = 0x800`, `O_DIRECTORY = 0x100000`, `O_SYMLINK = 0x200000`, `O_CLOEXEC = 0x1000000`, `O_NOFOLLOW_ANY = 0x20000000`.
  - `*at`: `AT_FDCWD = -2`, `AT_EACCESS = 0x10`, `AT_SYMLINK_NOFOLLOW = 0x20`, `AT_SYMLINK_FOLLOW = 0x40`, `AT_REMOVEDIR = 0x80`.
  - `renameatx_np`: `RENAME_SECLUDE = 0x1`, `RENAME_SWAP = 0x2`, `RENAME_EXCL = 0x4`, `RENAME_NOFOLLOW_ANY = 0x10`.
  - SDK 27.2에는 `O_RESOLVE_BENEATH = 0x1000`, `AT_SYMLINK_NOFOLLOW_ANY = 0x800`, `AT_RESOLVE_BENEATH = 0x2000`, `RENAME_RESOLVE_BENEATH = 0x20`도 정의되어 있으나 macOS 14.2 실기 지원 여부는 미검증이다.
- **`O_NOFOLLOW` 대 `O_NOFOLLOW_ANY` 실측 차이**:
  - `openat(dfd, "sym_sub/a.txt", O_RDONLY | O_NOFOLLOW)`는 **성공**한다(`O_NOFOLLOW`는 마지막 구성 요소만 검사).
  - `openat(dfd, "sym_sub/a.txt", O_RDONLY | O_NOFOLLOW_ANY)`는 **`ELOOP (62)`로 실패**한다(중간 경로 심볼릭 링크 차단).
  - `openat(sym_root_fd, "f.txt", O_RDONLY | O_NOFOLLOW_ANY)`는 **성공**한다(`dfd` 바깥 조상의 심볼릭 링크는 검사하지 않고 `dfd` 기준 상대 경로만 검사). 반면 절대 경로 `open("/tmp", O_NOFOLLOW_ANY)`는 `/tmp -> private/tmp` 때문에 `ELOOP (62)`로 실패한다. 따라서 볼트 루트 fd를 먼저 연 뒤 그 아래에서 구성 요소별 `openat(..., O_NOFOLLOW | O_CLOEXEC)` 또는 `O_NOFOLLOW_ANY`를 쓰는 것이 macOS 14.2+에서 안전하다.

### 4.2 `struct stat` 실측 레이아웃 (`arm64`, 64-bit inode)

`usr/include/sys/stat.h:158-176` (`__DARWIN_STRUCT_STAT64`), 전체 크기 **144B**, 정렬 **8B**:

| 필드 | 오프셋(B) | 크기(B) | C 타입 | 필드 | 오프셋(B) | 크기(B) | C 타입 |
|---|---|---|---|---|---|---|---|
| `st_dev` | 0 | 4 | `dev_t` (`i32`) | `st_birthtimespec` | 80 | 16 | `struct timespec` |
| `st_mode` | 4 | 2 | `mode_t` (`u16`) | `st_size` | 96 | 8 | `off_t` (`i64`) |
| `st_nlink` | 6 | 2 | `nlink_t` (`u16`) | `st_blocks` | 104 | 8 | `blkcnt_t` (`i64`) |
| `st_ino` | 8 | 8 | `ino64_t` (`u64`) | `st_blksize` | 112 | 4 | `blksize_t` (`i32`) |
| `st_uid` | 16 | 4 | `uid_t` (`u32`) | `st_flags` | 116 | 4 | `uint32_t` |
| `st_gid` | 20 | 4 | `gid_t` (`u32`) | `st_gen` | 120 | 4 | `uint32_t` |
| `st_rdev` | 24 | 4 | `dev_t` (`i32`, 4B 패딩 28..32) | `st_lspare` | 124 | 4 | `int32_t` |
| `st_atimespec` | 32 | 16 | `struct timespec` | `st_qspare` | 128 | 16 | `int64_t[2]` |
| `st_mtimespec` | 48 | 16 | `struct timespec` | | | | |
| `st_ctimespec` | 64 | 16 | `struct timespec` | | | | |

- `st_mode` 파일 종류 마스크 (`usr/include/sys/_types/_s_ifmt.h:35-42`, 실측 일치): `S_IFMT = 0xf000`, `S_IFIFO = 0x1000`, `S_IFCHR = 0x2000`, `S_IFDIR = 0x4000`, `S_IFBLK = 0x6000`, `S_IFREG = 0x8000`, `S_IFLNK = 0xa000`, `S_IFSOCK = 0xc000`.

### 4.3 디렉터리 열거: `fdopendir` · `readdir` 대 `readdir_r` · `getdirentries` · `getattrlistbulk`

- **`getdirentries`는 `arm64`에서 사용 불가**: `usr/include/dirent.h:204-212`는 `__DARWIN_64_BIT_INO_T`가 참일 때(Apple Silicon `arm64`에서 항상 1) `getdirentries`의 심볼을 `_getdirentries_is_not_available_when_64_bit_inodes_are_in_effect`로 바꿔 링크 오류를 강제한다.
- **`readdir_r`은 사용 중단(deprecated)**: `usr/include/dirent.h:114-115`와 `man 3 readdir`이 `{NAME_MAX}` 가변성 때문에 안전하게 쓸 수 없다고 명시하며 `readdir` 사용을 권고한다.
- **권장 대안 1(표준 POSIX): `fdopendir` + `readdir` + `closedir`**:
  - `DIR *fdopendir(int fd)` (`usr/include/dirent.h:134`, macOS 10.10+): 성공 시 `DIR *`를 반환하고 `fd`의 소유권을 가져가며 `FD_CLOEXEC`을 설정한다(`man 3 readdir`). 실패 시 `NULL` + `errno`이며 이때 `fd`는 호출자가 닫아야 한다.
  - `struct dirent *readdir(DIR *dirp)` (`usr/include/dirent.h:113`): macOS `DIR` 구조체는 버퍼(`__dd_buf`)와 뮤텍스(`__dd_lock`)를 핸들별로 가지므로(`dirent.h:80-90`) 서로 다른 `DIR *`에 대한 동시 호출은 스레드 안전하다. 끝(EOF)과 오류 모두 `NULL`을 반환하므로 **호출 전 반드시 `*__error() = 0`으로 초기화한 뒤 `NULL` 반환 시 `errno != 0`인지 확인**한다.
  - `int closedir(DIR *dirp)` (`usr/include/dirent.h:109`): 내부 `fd`도 함께 닫는다(성공 `0`, 실패 `-1` + `errno`).
  - `struct dirent` 실측 레이아웃 (`usr/include/sys/dirent.h:102-113`, 64-bit inode): 전체 크기 **1048B**, 정렬 **8B** — `d_ino`: off **0** (8B, `u64`), `d_seekoff`: off **8** (8B, `u64`), `d_reclen`: off **16** (2B, `u16`), `d_namlen`: off **18** (2B, `u16`), `d_type`: off **20** (1B, `u8`), `d_name`: off **21** (1024B, `[u8; 1024]`, 뒤에 3B 끝 패딩). `DT_*`: `DT_UNKNOWN=0`, `DT_FIFO=1`, `DT_CHR=2`, `DT_DIR=4`, `DT_BLK=6`, `DT_REG=8`, `DT_LNK=10`, `DT_SOCK=12`, `DT_WHT=14`(`sys/dirent.h:123-131`). 일부 파일시스템은 `DT_UNKNOWN`을 돌려줄 수 있어 필요 시 `fstatat(..., AT_SYMLINK_NOFOLLOW)`로 폴백한다.
- **권장 대안 2(저수준 일괄 시스템 호출): `getattrlistbulk`**:
  - `int getattrlistbulk(int dirfd, void *attrList, void *attrBuf, size_t bufSize, uint64_t options)` (`usr/include/sys/unistd.h:188`, `usr/include/sys/attr.h:81-91,409-456,591`, macOS 10.10+).
  - 반환값: 읽은 항목 수(`>0`), 끝(`0`), 실패(`-1` + `errno`). `ATTR_BIT_MAP_COUNT = 5`, 필수 비트 `ATTR_BULK_REQUIRED = ATTR_CMN_NAME (0x1) | ATTR_CMN_RETURNED_ATTRS (0x80000000)`. `struct attrlist` 크기 **24B**(align 4), `struct attrreference` 크기 **8B**(align 4). 실측에서 `readdir`은 `.`·`..` 포함 4건을 반환한 반면 `getattrlistbulk`는 `.`·`..`를 제외한 2건을 반환했다. `DIR` 힙 할당 없이 대량 볼트 스캔에 유리하지만 패킹 버퍼 파싱이 필요하므로 M1 기본은 `fdopendir` + `readdir`로 두고 필요 시 `getattrlistbulk`를 선택한다.

## 5. 프로세스 계보 · 신원 · 코드 서명

### 5.1 `proc_pidinfo` · `proc_pidpath` · `sysctl`

| 함수 | 원형(헤더:줄) | 반환값·errno 규약 |
|---|---|---|
| `proc_pidinfo` | `int proc_pidinfo(int pid, int flavor, uint64_t arg, void *buffer, int buffersize)` (`usr/include/libproc.h:96`) | 성공 시 버퍼에 쓴 바이트 수(`PROC_PIDTBSDINFO`는 `136`), **실패 시 `0` 반환 + `errno` 설정**(`ESRCH=3`, `ENOMEM=12`, `EPERM=1`, 실측 확인). `-1`이 아니라 `<= 0` 및 기대 크기 일치(`== 136`)를 검사해야 한다 |
| `proc_pidpath` | `int proc_pidpath(int pid, void *buffer, uint32_t buffersize)` (`usr/include/libproc.h:102`) | 버퍼 크기 `PROC_PIDPATHINFO_MAXSIZE = 4096`(`sys/proc_info.h:749`). 성공 시 경로 바이트 수(`>0`), **실패 시 `0` + `errno`(`ESRCH=3`)** 실측 확인 |
| `proc_pidpath_audittoken` | `int proc_pidpath_audittoken(audit_token_t *audittoken, void *buffer, uint32_t buffersize)` (`usr/include/libproc.h:103`) | macOS 11.0+. `audit_token_t`로 커널 내 `pidversion`까지 대조해 경로 조회. 성공 시 바이트 수(`>0`), **실패 시 `0` + `errno`(`ESRCH=3`, 바이너리 삭제 후 `ENOENT=2`)** 실측 확인 |
| `sysctl` | `int sysctl(int *name, u_int namelen, void *oldp, size_t *oldlenp, void *newp, size_t newlen)` (`usr/include/sys/sysctl.h:808-809`) | 성공 `0`, 실패 `-1` + `errno`. `{CTL_KERN=1, KERN_PROC=14, KERN_PROC_PID=1, pid}`로 `struct kinfo_proc`(크기 **648B**, align 8: `p_starttime` off 0 16B, `p_pid` off 40 4B, `e_ppid` off 560 4B, `e_tdev` off 572 4B) 조회 가능. `KERN_PROCARGS2=49`는 인자 문자열 조회용 |

- **공개 헤더 주의 1 (`libproc.h`)**: `usr/include/libproc.h:40-43`은 SDK에 포함되어 있으나 주석으로 "private interfaces ... subject to change"를 경고한다. 또한 커널 내부용 `PROC_PIDUNIQIDENTIFIERINFO`(`p_uniqueid`/`p_puniqueid`)는 공개 SDK `usr/include/sys/proc_info.h`에 **없다**(`grep -rn UNIQIDENTIFIER` 결과 0건).
- **`PROC_PIDTBSDINFO = 3`** (`usr/include/sys/proc_info.h:723-724`), **`struct proc_bsdinfo`** (`sys/proc_info.h:59-83`) 실측 레이아웃 — 전체 크기 **136B**, 정렬 **8B**:

| 필드 | 오프셋(B) | 크기(B) | 타입 | 필드 | 오프셋(B) | 크기(B) | 타입 |
|---|---|---|---|---|---|---|---|
| `pbi_flags` | 0 | 4 | `u32` | `rfu_1` | 44 | 4 | `u32` |
| `pbi_status` | 4 | 4 | `u32` | `pbi_comm` | 48 | 16 | `[u8; 16]` (`MAXCOMLEN=16`) |
| `pbi_xstatus` | 8 | 4 | `u32` | `pbi_name` | 64 | 32 | `[u8; 32]` |
| `pbi_pid` | 12 | 4 | `u32` | `pbi_nfiles` | 96 | 4 | `u32` |
| `pbi_ppid` | 16 | 4 | `u32` | `pbi_pgid` | 100 | 4 | `u32` |
| `pbi_uid` | 20 | 4 | `u32` | `pbi_pjobc` | 104 | 4 | `u32` |
| `pbi_gid` | 24 | 4 | `u32` | `e_tdev` | 108 | 4 | `u32` (제어 단말 없음 = `0xffffffff`, `NODEV=-1`) |
| `pbi_ruid` | 28 | 4 | `u32` | `e_tpgid` | 112 | 4 | `u32` |
| `pbi_rgid` | 32 | 4 | `u32` | `pbi_nice` | 116 | 4 | `i32` |
| `pbi_svuid` | 36 | 4 | `u32` | `pbi_start_tvsec` | 120 | 8 | `u64` (프로세스 시작 시각 초) |
| `pbi_svgid` | 40 | 4 | `u32` | `pbi_start_tvusec` | 128 | 8 | `u64` (프로세스 시작 시각 마이크로초) |

- 제어 단말·상태 플래그 (`usr/include/sys/proc_info.h:103-111`): `PROC_FLAG_TRACED = 0x2`, `PROC_FLAG_INEXIT = 0x4`, `PROC_FLAG_LP64 = 0x10`, `PROC_FLAG_SLEADER = 0x20`, `PROC_FLAG_CTTY = 0x40`, `PROC_FLAG_CONTROLT = 0x80`. `struct proc_bsdshortinfo`(`PROC_PIDT_SHORTBSDINFO = 13`)는 크기 **64B**(align 4)이나 시작 시각과 `e_tdev`가 없으므로 계보 검증에는 `proc_bsdinfo`를 쓴다.

### 5.2 `libbsm` 감사 토큰 해석

| 함수 | 원형(헤더:줄) | 반환값·비고 |
|---|---|---|
| `audit_token_to_pid` | `pid_t audit_token_to_pid(audit_token_t atoken)` (`usr/include/bsm/libbsm.h:1548`) | `audit_token_t`(32B)를 **값으로 전달**. PID 반환 |
| `audit_token_to_pidversion` | `int audit_token_to_pidversion(audit_token_t atoken)` (`usr/include/bsm/libbsm.h:1576`) | 같은 PID의 세대를 구분하는 버전 정수 반환 |
| `audit_token_to_euid` | `uid_t audit_token_to_euid(audit_token_t atoken)` (`usr/include/bsm/libbsm.h:1492`) | 상대 유효 UID 반환(`getpeereid` 결과와 일치함을 실측 확인) |

- `audit_token_t`는 `usr/include/mach/message.h:506-508`에 `typedef struct { unsigned int val[8]; } audit_token_t;`로 정의된다(크기 **32B**, 정렬 **4B**). 내부 인덱스 배치에 직접 의존하지 않고 `libbsm` 함수로만 꺼내라고 헤더가 명시한다(`mach/message.h:500-505`, `bsm/libbsm.h:1416-1425`).

### 5.3 `cdhash` 조회: `csops`·`csops_audittoken` 대 Security 프레임워크

#### (1) `csops` · `csops_audittoken` — **공개 SDK 헤더 없음**

- **사실 확인**: MacOSX.sdk 27.2의 `usr/include` 및 `Security.framework/Headers` 전체를 검색한 결과(`grep -rn csops`, `grep -rn CS_OPS_`), `<sys/codesign.h>`는 공개 SDK에 **존재하지 않는다**. `csops`·`csops_audittoken`의 C 원형과 `CS_OPS_CDHASH`, `CS_OPS_STATUS` 등 상수 정의가 공개 헤더에 전혀 없다.
- 존재하는 것은 시스템 호출 번호(`usr/include/sys/syscall.h:209-210`: `SYS_csops = 169`, `SYS_csops_audittoken = 170`)와 동적 링크 심볼(`usr/lib/system/libsystem_kernel.tbd:148`: `_csops`, `_csops_audittoken`)뿐이다.
- XNU 비공개 인터페이스 기준 원형(`int csops_audittoken(pid_t pid, unsigned int ops, void *useraddr, size_t usersize, audit_token_t *token)`)과 `ops=5`(`CS_OPS_CDHASH`, 20B), `ops=0`(`CS_OPS_STATUS`, 4B)를 실측한 결과, 실행 중인 프로세스의 커널 메모리 cdhash(20B)와 상태 워드를 디스크 접근 없이 즉시 반환했고, 실행 파일이 삭제되거나 다른 바이너리로 교체된 뒤에도 원래 실행 중인 프로세스의 cdhash를 유지했으며, 프로세스 종료 뒤에는 `-1` + `ESRCH(3)`을 반환했다.
- **위험**: 공개 SDK 헤더에 없는 비공개 ABI이므로 SEC-2의 "macOS SDK 헤더 대조" 원칙과 충돌하고 향후 macOS에서 상수·동작이 바뀔 위험이 있다.

#### (2) Security 프레임워크 공개 대안 (권장 — 단, `SecCodeCheckValidity` 선행 필수)

모든 원형과 상수가 공개 SDK 헤더(`System/Library/Frameworks/Security.framework/Headers/SecCode.h`, `CSCommon.h`, `SecRequirement.h`, `SecBase.h`)에 정의되어 있다.

| 함수 | 원형(헤더:줄) | 비고 |
|---|---|---|
| `SecCodeCopySelf` | `OSStatus SecCodeCopySelf(SecCSFlags flags, SecCodeRef *self)` (`SecCode.h:63`) | 데몬 자신의 `SecCodeRef` 획득(`CFRelease` 필요) |
| `SecCodeCopyGuestWithAttributes` | `OSStatus SecCodeCopyGuestWithAttributes(SecCodeRef host, CFDictionaryRef attributes, SecCSFlags flags, SecCodeRef *guest)` (`SecCode.h:189-190`) | `host = NULL`, `attributes = { kSecGuestAttributeAudit: CFData(audit_token_t) }`. `audit_token_t`의 `pidversion`까지 커널에서 검증(종료된 프로세스 실측: `100003 = UNIX[ESRCH]`) |
| `SecCodeCheckValidity` | `OSStatus SecCodeCheckValidity(SecCodeRef code, SecCSFlags flags, SecRequirementRef requirement)` (`SecCode.h:237-238`) | **필수 단계**. `flags = kSecCSNoNetworkAccess (0x20000000)`로 디스크 서명과 실행 중 커널 상태의 일치를 검증 |
| `SecRequirementCreateWithString` | `OSStatus SecRequirementCreateWithString(CFStringRef text, SecCSFlags flags, SecRequirementRef *requirement)` (`SecRequirement.h:87-88`) | 예: `cdhash H"<40자리 hex>"`로 기대 cdhash를 직접 검증(실측: 일치 시 `0`, 불일치 시 `-67050 errSecCSReqFailed`) |
| `SecCodeCopySigningInformation` | `OSStatus SecCodeCopySigningInformation(SecStaticCodeRef code, SecCSFlags flags, CFDictionaryRef *information)` (`SecCode.h:528-529`) | `flags = kSecCSDynamicInformation (0x8) \| kSecCSSigningInformation (0x2)`. `SecCodeRef` 전달 가능 |

- **주요 상수·키** (`SecCode.h:127,472,498,511,516-517`, `CSCommon.h:112,257,344,396`, `SecBase.h:326`, 실측 일치):
  - `errSecSuccess = 0`, `errSecCSNoSuchCode = -67065`, `errSecCSUnsigned = -67062`, `errSecCSReqFailed = -67050`, `errSecCSStaticCodeChanged = -67034`
  - `kSecCSDefaultFlags = 0`, `kSecCSNoNetworkAccess = 0x20000000`, `kSecCSSigningInformation = 0x2`, `kSecCSDynamicInformation = 0x8`
  - `kSecCodeSignatureAdhoc = 0x2`, `kSecCodeSignatureRuntime = 0x10000`, `kSecCodeSignatureLinkerSigned = 0x20000`
  - `kSecCodeStatusValid = 0x1`, `kSecCodeStatusHard = 0x100`, `kSecCodeStatusKill = 0x200`, `kSecCodeStatusDebugged = 0x10000000`
  - 사전 키: `kSecCodeInfoUnique`(`CFData`, 20B cdhash — `csops_audittoken(5)` 출력과 바이트 단위로 100% 일치 실측), `kSecCodeInfoCdHashes`(`CFArray<CFData>`), `kSecCodeInfoFlags`(`CFNumber`, 정적 서명 플래그), `kSecCodeInfoStatus`(`CFNumber`, 동적 커널 상태 워드 — `csops_audittoken(0)` 출력과 일치 실측).
- **중대 보안 실측 결과 (디스크 바이너리 교체 공격)**:
  - ad-hoc + hardened runtime(`--options runtime`)으로 서명된 실행 파일 A를 실행한 뒤, 디스크의 같은 경로를 다른 ad-hoc + hardened runtime 실행 파일 B로 교체하고 `SecCodeCopyGuestWithAttributes(kSecGuestAttributeAudit)`를 호출했다.
  - **`SecCodeCheckValidity`를 건너뛰고 바로 `SecCodeCopySigningInformation`을 호출하면 `errSecSuccess (0)`와 함께 `kSecCodeInfoUnique`가 실행 중인 A가 아니라 교체된 디스크 파일 B의 cdhash를 반환했다!** (`SecCode.h:318-329`의 경고와 일치.)
  - 반대로 **`SecCodeCheckValidity(code, kSecCSNoNetworkAccess, req)`를 호출하면 즉시 `-67034 (errSecCSStaticCodeChanged)`로 거부**했다. 실행 파일이 삭제된 경우에는 `SecCodeCopyGuestWithAttributes` 자체가 `100002 (UNIX[ENOENT])`로 실패(fail-closed)한다.
  - 주의: `kSecCSMatchGuestRequirementInKernel (1 << 23)`을 `cdhash H"..."` 요구식에 붙이면 실측에서 `-67052 (errSecCSReqInvalid)`가 반환되므로 쓰지 않고 `kSecCSNoNetworkAccess`만 사용한다.
- **권장 검증 절차**: (1) `SecCodeCopyGuestWithAttributes(NULL, @{kSecGuestAttributeAudit: tok}, 0, &code)` → (2) `SecCodeCheckValidity(code, kSecCSNoNetworkAccess, self_cdhash_req)`가 `errSecSuccess`인지 확인 → (3) `SecCodeCopySigningInformation(code, kSecCSDynamicInformation | kSecCSSigningInformation, &info)`에서 `kSecCodeInfoUnique` 바이트가 데몬 자신의 cdhash와 같은지 재확인하고, 앱 역할 부여 시 `kSecCodeInfoFlags`에 `kSecCodeSignatureRuntime (0x10000)`가 켜져 있고 `kSecCodeInfoStatus`에 `kSecCodeStatusValid (0x1)`가 켜져 있으며 `kSecCodeStatusDebugged (0x10000000)`가 꺼져 있는지 확인한다.

### 5.4 PID 재사용 방지 방법

1. **직접 접속 상대**: `LOCAL_PEERPID`만 쓰지 않고 반드시 `LOCAL_PEERTOKEN`(`audit_token_t`)을 받아 `SecCodeCopyGuestWithAttributes(kSecGuestAttributeAudit)` + `SecCodeCheckValidity`, `proc_pidpath_audittoken`, `audit_token_to_pid`/`euid`/`pidversion`을 호출한다. 커널이 `pidversion`까지 대조하므로 프로세스가 종료되거나 PID가 재사용되면 즉시 `ESRCH`/`100003`으로 거부된다(실측 확인).
2. **계보 추적(`pid -> ppid -> ... -> 1`)**: 공개 SDK에 `PROC_PIDUNIQIDENTIFIERINFO`가 없으므로 `proc_pidinfo(pid, PROC_PIDTBSDINFO, ...)`(또는 `sysctl KERN_PROC_PID`)로 매 단계 다음을 검증한다.
   - **시각 단조성**: 부모 `P`의 `(pbi_start_tvsec, pbi_start_tvusec)`는 자식 `C`의 시작 시각보다 **작거나 같아야 한다**(`P.start <= C.start`). PID가 재사용된 새 부모는 `C`보다 나중에 생성되므로 `P.start > C.start`로 탐지된다(실측 확인).
   - **앞뒤 재조회(bracketing)**: `C` 조회 → `P` 조회 → `C`를 다시 조회해 `C`의 `(pbi_ppid, pbi_start_tvsec, pbi_start_tvusec)`가 변하지 않았음을 확인한다(중간 종료·고아화·재사용 경쟁 차단).
   - **실패 시 기본 거부(fail-closed)**: 어느 단계든 조회 실패·순환·깊이 한도 초과·시각 역전 시 계보 확인 실패로 판정해 도구 역할(PLAN 3.1)로만 제한한다.
   - **`kestrel resume` 선등록(PLAN 3.5)**: `kestrel resume`이 데몬 소켓에 연결하면 데몬이 소켓의 `LOCAL_PEERTOKEN`에서 `(pid, pidversion)`과 `proc_bsdinfo`의 `(pbi_start_tvsec, pbi_start_tvusec)`를 함께 기록한다. 이후 `exec`로 공급자 CLI가 되어도 PID·시작 시각은 유지되고, 종료 후 같은 PID가 재사용되면 시작 시각이 달라져 오탐을 막는다.

## 6. 난수

| 함수 | 원형(헤더:줄) | 반환값·errno·제약 |
|---|---|---|
| `getentropy` | `int getentropy(void *buffer, size_t size)` (`usr/include/sys/random.h:38`) | macOS 10.12+. 성공 `0`, 실패 `-1` + `errno`. **호출당 최대 256바이트**. `man 2 getentropy`는 256B 초과 시 `EIO(5)`라고 적으나 **macOS 27.2.1 실측에서는 `EINVAL(22)`를 반환**했다(`getentropy(32)=0`, `getentropy(256)=0`, `getentropy(257)=-1 err=22`). fd를 쓰지 않아 fd 고갈·샌드박스에도 동작 |
| `arc4random_buf` | `void arc4random_buf(void *buf, size_t nbytes)` (`usr/include/_stdlib.h:293`) | macOS 10.7+. 반환값 `void`(실패 없음), 임의 길이 지원(실측 300B 성공). 커널 엔트로피로 시드되는 CSPRNG |

- Kestrel 128비트 ID(PLAN 3.2: 48비트 밀리초 + 80비트 난수 = 10바이트)는 256바이트 이하이므로 `getentropy` 1회로 안전하게 채울 수 있다. 256바이트를 넘는 버퍼는 256바이트 단위로 나누어 `getentropy`를 부르거나 `arc4random_buf`를 쓴다.

## 7. 링크 요구 사항

`usr/lib/libSystem.B.tbd:10-25`는 `/usr/lib/system/libsystem_kernel.dylib`과 `/usr/lib/system/libsystem_c.dylib`을 재내보내기(re-export)하며, `usr/lib/libproc.tbd`는 `libSystem.tbd`로의 심볼릭 링크다(`ls -la` 실측 확인). Rust `std`가 `-lSystem`을 기본 링크하므로 `libSystem`에 속한 함수(`libproc` 포함)는 별도 `#[link]`가 필요 없다. 반면 **`libbsm`(`/usr/lib/libbsm.0.dylib`)과 `Security`·`CoreFoundation` 프레임워크는 별도 링크가 필수다.**

| 영역·함수 | 실제 제공 라이브러리 | SDK `.tbd` 출처 | Rust `#[link]` 필요 여부 |
|---|---|---|---|
| `__error`, `posix_spawn`, `posix_spawn_file_actions_*`, `posix_spawnattr_*`, `kill`, `sigprocmask`, `socket`, `bind`, `listen`, `accept`, `connect`, `getsockopt`, `setsockopt`, `socketpair`, `flock`, `fcntl`, `openat`, `fstatat`, `renameat`, `renameatx_np`, `unlinkat`, `mkdirat`, `getattrlistbulk`, `getentropy` | `libsystem_kernel.dylib` (`libSystem.B.dylib` 재내보냄) | `usr/lib/system/libsystem_kernel.tbd:29,133,138,148,172,174,179,181,183,187,211,215,288,298,364-405,442,457,461-462,508` | 불필요 (`libSystem` 기본 링크) |
| `posix_spawnp`, `waitpid`, `killpg`, `sigaction`, `getpeereid`, `clock_gettime`, `localtime_r`, `fdopendir`, `readdir`, `readdir_r`, `closedir`, `dirfd`, `sysctl`, `arc4random_buf` | `libsystem_c.dylib` (`libSystem.B.dylib` 재내보냄) | `usr/lib/system/libsystem_c.tbd:107,119-120,126,132,158,185,187,206,214,226,251,276` | 불필요 (`libSystem` 기본 링크) |
| `proc_pidinfo`, `proc_pidpath`, `proc_pidpath_audittoken` (`libproc`) | `libsystem_kernel.dylib` (`libproc.tbd -> libSystem.tbd`) | `usr/lib/system/libsystem_kernel.tbd:417-418`, `usr/lib/libproc.tbd` | **불필요** (`libSystem`에 포함, `rustc` 링크 실측) |
| `csops`, `csops_audittoken` (비공개 헤더) | `libsystem_kernel.dylib` (`libSystem.B.dylib` 재내보냄) | `usr/lib/system/libsystem_kernel.tbd:148` | 불필요 (단, 공개 헤더 부재로 미권장) |
| `audit_token_to_pid`, `audit_token_to_pidversion`, `audit_token_to_euid` (`libbsm`) | `/usr/lib/libbsm.0.dylib` | `usr/lib/libbsm.tbd:42-43` | **필수**: `#[link(name = "bsm")]` (미지정 시 `_audit_token_to_pid` 미정의 링크 오류 실측) |
| `SecCodeCopySelf`, `SecCodeCopyGuestWithAttributes`, `SecCodeCheckValidity`, `SecCodeCopySigningInformation`, `SecRequirementCreateWithString` | `Security.framework` | `System/Library/Frameworks/Security.framework/Security.tbd:429,431-432,613,1744` | **필수**: `#[link(name = "Security", kind = "framework")]` (+ `CF*`용 `#[link(name = "CoreFoundation", kind = "framework")]`) |

- **Rust 2024 링크 실측**: 위 52개 심볼을 참조하는 Rust 2024 바이너리를 `rustc --edition 2024 -O -D warnings`로 경고 0개 빌드·실행(`linked_symbols=52`)했고, `otool -L` 결과 `/usr/lib/libbsm.0.dylib`, `/System/Library/Frameworks/Security.framework/Versions/A/Security`, `/usr/lib/libSystem.B.dylib` 3개만 링크됨을 확인했다.

```rust
#[link(name = "bsm")]
unsafe extern "C" {
    fn audit_token_to_pid(atoken: AuditToken) -> i32;
    fn audit_token_to_pidversion(atoken: AuditToken) -> core::ffi::c_int;
    fn audit_token_to_euid(atoken: AuditToken) -> u32;
}

unsafe extern "C" {
    fn __error() -> *mut core::ffi::c_int;
    fn fcntl(fd: core::ffi::c_int, cmd: core::ffi::c_int, ...) -> core::ffi::c_int;
    fn openat(
        fd: core::ffi::c_int,
        path: *const core::ffi::c_char,
        oflag: core::ffi::c_int,
        ...
    ) -> core::ffi::c_int;
}
```

## 8. Kestrel 적용 결론 · 주요 위험 · 미검증 항목

### 8.1 Kestrel 적용 결론

1. **공개 헤더 부재·버전 제약 API와 macOS 14.2+ 대안 확정**:
   - `csops`·`csops_audittoken`·`CS_OPS_CDHASH`와 `PROC_PIDUNIQIDENTIFIERINFO`는 공개 SDK 헤더에 없다. cdhash·서명 검증은 공개 **Security 프레임워크**(`SecCodeCopyGuestWithAttributes(kSecGuestAttributeAudit)` + `SecCodeCheckValidity(kSecCSNoNetworkAccess)` + `SecCodeCopySigningInformation`)를 쓰고, 계보 PID 재사용 방지는 `LOCAL_PEERTOKEN` + `proc_bsdinfo`의 시작 시각 단조성·재조회로 구현한다.
   - `getdirentries`는 `arm64`에서 링크 금지되고 `readdir_r`은 deprecated이므로 디렉터리 열거는 **`fdopendir` + `readdir` + `closedir`**(또는 고속 대량 스캔 시 `getattrlistbulk`)를 쓴다.
   - `posix_spawn_file_actions_addchdir`(macOS 26.0+)와 `pipe2`/`dup3`(macOS 27.0+)은 macOS 14.2 대상에서 쓸 수 없으므로 **`posix_spawn_file_actions_addchdir_np`**와 `pipe` + `fcntl(F_SETFD, FD_CLOEXEC)`을 쓴다.
2. **Security 프레임워크 cdhash 검증 시 `SecCodeCheckValidity` 선행 필수**:
   - 실측으로 입증했듯 `SecCodeCheckValidity` 없이 `SecCodeCopySigningInformation`만 부르면 실행 뒤 디스크에서 교체된 바이너리의 cdhash를 읽어 스푸핑을 허용한다. 반드시 `SecCodeCheckValidity(code, kSecCSNoNetworkAccess, req)`가 `errSecSuccess`를 돌려준 뒤에만 `kSecCodeInfoUnique`·`kSecCodeInfoFlags`(`kSecCodeSignatureRuntime`)·`kSecCodeInfoStatus`를 신뢰한다.
3. **`arm64` ABI·링크 규칙을 `kestrel-sys` 테스트로 고정**:
   - `fcntl`·`openat`은 반드시 가변 인자(`...`)로 선언하고 `openat`의 `mode`는 `c_uint`로 승격 전달한다. `posix_spawn*`는 반환값 자체가 `errno`이고 `proc_pidinfo`/`proc_pidpath`는 실패 시 `0`을 반환한다는 규약을 래퍼에서 구분 처리한다.
   - `libproc`은 `libSystem`에 포함되어 추가 링크가 필요 없고, `libbsm`(`#[link(name = "bsm")]`)과 `Security`·`CoreFoundation` 프레임워크만 명시 링크한다. M1 시험에 `struct` 크기·오프셋 단언을 넣어 SEC-2 대조를 자동화한다.

### 8.2 주요 위험

1. **`fcntl`/`openat` 비가변 인자 선언 UB**: `arm64`에서 가변 인자가 스택(`[sp]`)으로 넘어가므로 고정 인자 FFI 선언은 파일 권한 손상·`F_GETPATH` 크래시를 일으킨다.
2. **디스크 교체된 실행 파일의 Security 프레임워크 오판**: `SecCodeCheckValidity` 누락 시 디스크 바꿔치기로 cdhash를 속일 수 있으며, 정상 업그레이드 중 파일이 삭제·교체되면 `SecCodeCopyGuestWithAttributes`/`SecCodeCheckValidity`가 실패(fail-closed)하므로 데몬은 재연결 또는 재시작 안내를 두어야 한다.
3. **`libproc.h`의 비공개 경고와 `struct tm` 문서 오기**: `libproc.h`는 SDK 헤더에 포함되지만 Apple이 변경 가능성을 경고하므로 필요 시 `sysctl(KERN_PROC_PID)` 폴백 경로를 고려한다. `struct tm`은 `man 3 localtime_r`과 달리 `tm_gmtoff`가 off 40, `tm_zone`이 off 48이다.
4. **파일시스템별 `renameatx_np(RENAME_EXCL)` 차이**: APFS에서는 `EEXIST`로 동작하지만 미지원 파일시스템(외장 exFAT·네트워크 볼륨 등)에서는 `ENOTSUP(45)`가 날 수 있으므로, 새 파일 배타 생성은 `openat(O_CREAT | O_EXCL | O_NOFOLLOW)`을 기본으로 하고 `renameatx_np(RENAME_EXCL)`은 `ENOTSUP` 오류를 명시 처리한다.

### 8.3 검증 명령 로그

- SDK·도구 확인: `xcrun --show-sdk-path`, `sw_vers`, `uname -m`, `rustc --version`, `clang --version`, `ls -la <SDK>/usr/lib/libproc.tbd`, `grep -rn csops <SDK>/usr/include`, `grep -rn CS_OPS_ <SDK>/usr/include`, `grep -rn UNIQIDENTIFIER <SDK>/usr/include`, `grep -rn csops <SDK>/usr/lib`
- ABI·실행·보안 실험(임시 폴더에서 `ulimit -f 204800`, `ulimit -t 15`, `timeout 10` 적용, 회신 전 삭제):
  - 구조체 크기·오프셋·상수 프로브: `clang -Wall -Wextra -Werror -arch arm64 -mmacosx-version-min=14.2` 빌드·실행
  - 가변 인자 어셈블리 확인: `clang -S -O2 -arch arm64 -mmacosx-version-min=14.2`
  - 심볼 이름 비교: `nm -u` (`arm64` 실행 파일 대 `clang -c -arch x86_64 -mmacosx-version-min=14.2` 오브젝트)
  - 런타임 동작(`posix_spawn`, `killpg`, `socketpair`, `flock`, `fcntl`, `clock_gettime`, `localtime_r`, `openat`, `O_NOFOLLOW_ANY`, `fstatat`, `renameatx_np`, `fdopendir`/`readdir`, `getattrlistbulk`, `proc_pidinfo`, `proc_pidpath`, `getentropy`, `arc4random_buf`) 및 Security 프레임워크 디스크 교체·종료 프로브(`codesign --force --sign - --options runtime` 서명 바이너리 포함): `clang -Wall -Wextra -Werror -arch arm64 -mmacosx-version-min=14.2 -lbsm -framework Security -framework CoreFoundation` 빌드·실행
  - Rust 링크 검증: `rustc --edition 2024 -O -D warnings` + `otool -L` (52개 심볼 성공, `#[link(name = "bsm")]` 생략 시 링크 실패 확인)

### 8.4 미검증 항목

- **macOS 14.2 실기 실행**: 모든 실험은 macOS 27.2.1 호스트 + `-mmacosx-version-min=14.2`로 수행했다. 특히 SDK 27.2의 `O_RESOLVE_BENEATH`·`AT_RESOLVE_BENEATH`·`RENAME_RESOLVE_BENEATH`·`AT_SYMLINK_NOFOLLOW_ANY`는 macOS 14.2 커널 지원 여부가 미검증이다.
- **별도 프로세스 간 `bind`/`listen`/`connect`/`accept` 소켓 실측**: 실행 샌드박스가 Unix 도메인 `connect()`를 `EPERM(1)`로 차단해, 소켓 상대 신원 조회는 `socketpair` 실측으로, 교차 프로세스 `audit_token_t`·`SecCode`·`csops_audittoken` 검증은 자식 프로세스가 커널에서 받은 토큰을 파이프로 전달해 수행했다. 실제 `accept` fd에서의 `LOCAL_PEERTOKEN`은 M1 통합 시험에서 확인한다.
- **비APFS 파일시스템 동작**: 외장 exFAT·네트워크 볼륨에서의 `renameatx_np(RENAME_EXCL)`(`ENOTSUP`)과 `flock`·`O_NOFOLLOW_ANY` 동작.
- **`x86_64` 런타임 실행**: `$INODE64` 심볼 이름은 `clang -c -arch x86_64` + `nm -u`로만 확인했고 실제 x86_64 실행은 미수행(Kestrel 대상은 Apple Silicon `arm64`).

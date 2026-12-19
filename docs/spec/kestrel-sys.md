# kestrel-sys 명세 (M1: POSIX 부분)

- 근거: `docs/PLAN.md` 3.1·3.4·3.7, SEC-2·SEC-3·SEC-4·SEC-7, `docs/research/posix.md`
- 대상: macOS 14.2 이상, Apple Silicon(`aarch64-apple-darwin`). 다른 대상에서는 `compile_error!`로 멈춘다.
- 공통 규칙은 `docs/spec/m1.md` 1장이다.

## 1. crate 규칙

- lint: 작업 공간 lint를 물려받지 않고 `[lints]`를 직접 쓴다. 작업 공간 표에서 `unsafe_code`만 빼고, rust `unsafe_op_in_unsafe_fn = "deny"`, clippy `multiple_unsafe_ops_per_block = "deny"`를 더한다. 그 밖의 clippy deny 7종은 같다.
- FFI 선언
  - 모듈 단위 `unsafe extern "C"` 블록에 둔다. 정수만 받고 메모리를 건드리지 않는 함수(`geteuid`·`getpid`·`kill`·`killpg`·`flock`)는 `safe fn`으로 선언한다. 포인터를 받는 함수는 `unsafe` 블록 하나에 호출 하나다.
  - 가변 인자 함수(`fcntl`·`openat`)는 `...`로 선언하고 `openat`의 모드는 `c_uint`로 넘긴다(arm64에서 가변 인자는 스택으로 간다).
  - 구조체 출력은 C 정렬에 맞춘 바이트 버퍼(`#[repr(C, align(8))]`)로 받는다. 필드는 ABI 대조가 확인한 위치에서 안전한 코드로 읽는다. 호출자가 채워 넘기는 구조체(`pollfd`·`sigaction`)만 `#[repr(C)]` 형으로 정의한다.
- 반환 규약: `-1`과 errno를 쓰는 함수, 반환값이 곧 errno인 `posix_spawn*`, 성공(`0`)한 뒤 출력 길이를 추가로 확인하는 `sysctl`(실패는 `-1`과 errno)을 호출마다 구분한다. errno는 `__error()`로 호출 직후 읽는다.
- `EINTR`이면 같은 인자로 다시 부른다. 제한 시간이 있는 호출은 남은 시간으로 다시 부른다.
- 대장: `unsafe` 자리마다 `docs/security/unsafe.md`에 한 행을 쓴다. 불변식에는 그 자리에서 메모리 안전이 성립하는 근거를 쓴다: 포인터의 유효 범위·길이·수명·정렬, 다른 스레드와의 관계. `unsafe extern` 블록의 행에는 `safe fn`마다 메모리를 건드리지 않는 근거를 쓴다.
- 오류: `enum Error { Os { call: &'static str, errno: i32 }, Invalid(&'static str), Limit(&'static str), Unsupported(&'static str) }`. `Os`의 표시는 `<call>: errno <n>`이다.
- ABI 대조(SEC-2)
  - crate 안의 시험 모듈이 C 탐침을 `std::env::temp_dir()` 아래 새로 만든 폴더(이미 있으면 실패, 시험 끝에 지움)에 쓰고, `xcrun clang -arch arm64 -mmacosx-version-min=14.2 -Wall -Werror`로 만들어 실행한다.
  - 탐침이 출력한 값과 Rust 쪽 정의가 모두 같아야 한다: sys가 쓰는 구조체의 크기·정렬, 읽는 필드의 위치, 모든 상수.
  - `xcrun`이나 clang이 없으면 시험이 실패한다(건너뛰지 않음).
  - 기능마다 자기가 쓰는 항목을 더한다.

## 2. 기능

### ① 뼈대·ABI 대조·경로·난수·시간대

- 뼈대: crate, lint 표, ABI 대조 시험, 대장 첫 행.
- `random::fill(buf: &mut [u8]) -> Result<(), Error>`
  - `getentropy`를 256바이트씩 부른다. 빈 버퍼는 바로 성공한다.
- `time::local_offset(unix_seconds: i64) -> Result<i32, Error>`
  - `localtime_r`의 `tm_gmtoff`(초, 동쪽이 양수)를 돌려준다. `tm_zone`은 읽지 않는다.
  - `NULL`이면 `Os`, 절댓값이 86,400 이상이면 `Invalid`다.
- `time::monotonic_raw() -> Duration`
  - `clock_gettime(CLOCK_MONOTONIC_RAW)`. 잠자기 동안에도 늘어난다.
  - `std::time::Instant`는 잠자기 동안 멈추므로 제한 시간에는 이것을 쓴다.
  - 올바른 시계 ID로는 실패하지 않는다. `EINTR` 밖의 실패에서는 프로세스를 끝낸다(`abort`).
- `fs::Dir`: 신뢰한 루트 폴더 핸들(SEC-4). `OwnedFd`를 갖고 Drop에서 닫는다. `AsFd`와 `try_clone`을 구현한다.
  - `Dir::open(path: &Path)`: 절대 경로만 받는다. `O_RDONLY|O_DIRECTORY|O_CLOEXEC`로 연다. 루트까지의 링크는 따른다(사용자가 고른 신뢰 경로).
  - 상대 경로 `rel: &Path`의 규칙. 하나라도 어기면 `Invalid`다.
    - 비어 있지 않고 `/`로 시작하거나 끝나지 않는다.
    - 성분마다 비어 있지 않고 `.`·`..`가 아니며 NUL이 없고 255바이트 이하다.
    - 전체 1,023바이트 이하, 성분 64개 이하다.
  - 해석
    - 여러 성분은 `openat(…, O_NOFOLLOW_ANY)`로 한 번에 열어 중간 링크까지 거부한다.
    - 이름을 만들거나 지우거나 바꾸거나 조회하는 호출은 부모를 이렇게 연 뒤 마지막 성분 하나로 부른다.
    - 마지막 성분이 링크일 때: `open_dir`·`open_file`·`create_file`·`open_or_create`·`create_dir`·`remove_dir`은 실패하고, `remove_file`·`rename`·`rename_new`·`metadata`는 링크를 따라가지 않고 링크 자신을 다룬다.
  - `open_dir(&self, rel) -> Result<Dir>`: `O_RDONLY|O_DIRECTORY|O_NOFOLLOW_ANY|O_CLOEXEC`.
  - `open_file(&self, rel) -> Result<File>`
    - `O_RDONLY|O_NOFOLLOW_ANY|O_CLOEXEC|O_NONBLOCK`로 연다.
    - 연 fd를 `fstat`해 일반 파일이 아니면 `Invalid`다.
  - `create_file(&self, rel) -> Result<File>`: `O_WRONLY|O_CREAT|O_EXCL|O_NOFOLLOW_ANY|O_CLOEXEC`, 권한 0600.
  - `open_or_create(&self, rel) -> Result<File>`
    - `O_RDWR|O_CREAT|O_NOFOLLOW_ANY|O_CLOEXEC|O_NONBLOCK`, 권한 0600.
    - 일반 파일이 아니면 `Invalid`다.
  - `create_dir(&self, rel)`: `mkdirat`, 권한 0700.
  - `remove_file(&self, rel)`·`remove_dir(&self, rel)`: `unlinkat`(폴더는 `AT_REMOVEDIR`).
  - `rename(&self, from, to_dir: &Dir, to)`: `renameat`. 대상이 있으면 원자적으로 바꾼다.
  - `rename_new(&self, from, to_dir: &Dir, to)`
    - `renameatx_np(RENAME_EXCL)`. 대상이 있으면 `Os`(`EEXIST`)다.
    - `ENOTSUP`이면 `Unsupported`다. 다른 방법으로 대신하지 않는다.
  - `metadata(&self, rel) -> Result<Metadata>`: `fstatat(AT_SYMLINK_NOFOLLOW)`.
    - `Metadata { kind, len: u64, mode: u16, uid: u32, dev: i32, ino: u64, modified: (i64, u32) }`
    - `mode`는 권한 비트(`0o7777`)이고, `modified`는 (초, 나노초)다.
    - `kind`는 `File`·`Dir`·`Symlink`·`Other`다.
  - `entries(&self) -> Result<Vec<Entry>>`
    - `openat(self, ".", O_RDONLY|O_DIRECTORY|O_CLOEXEC)`로 새로 연 fd(읽기 위치를 따로 갖는다)로 `fdopendir` → `readdir` → `closedir`. `readdir` 전에 errno를 0으로 두고, `NULL`이면 errno로 끝과 오류를 가린다.
    - `.`·`..`를 빼고 `Entry { name: OsString, kind }`를 이름 바이트순으로 돌려준다. `DT_UNKNOWN`이면 `fstatat(AT_SYMLINK_NOFOLLOW)`으로 종류를 구한다.
    - 항목이 100,000개를 넘으면 `Limit`다.
  - `sync(&self)`: `fsync`.
- 완료 조건
  1. ABI 대조가 ①이 쓰는 구조체(`stat`·`tm`·`timespec`·`dirent`)와 상수를 모두 확인한다.
  2. 경로 규칙: 빈 문자열, `/a`, `a/`, `a//b`, `.`, `..`, `a/../b`, NUL, 256바이트 성분, 1,024바이트 경로, 65 성분이 모두 `Invalid`다.
  3. 상대 경로의 링크: 중간 성분이 링크면 모든 호출이 실패한다. 마지막 성분이 링크면 위 해석 규칙대로 실패하거나 링크 자신만 다룬다. 어느 경우에도 링크가 가리키는 루트 밖은 읽히거나 바뀌지 않는다.
  3a. `entries`를 같은 `Dir`에서 두 번, 두 스레드에서 함께 불러도 같은 목록이다.
  4. 경로 교체 경쟁: 다른 스레드가 루트 안 폴더를 루트 밖을 가리키는 링크와 계속 맞바꾸는 동안 `open_file`·`create_file`을 수천 번 불러도 루트 밖 파일을 읽거나 만들지 않는다.
  5. umask 022에서 만든 파일은 0600, 폴더는 0700이다.
  6. `rename_new`는 대상이 있으면 `EEXIST`이고, `rename`은 대상을 바꾼다.
  7. `random::fill`: 0·1·256·257·10,000바이트가 성공하고, 10,000바이트를 두 번 받으면 서로 다르다.
  8. `local_offset`: 시험이 자기 시험 실행 파일을 `TZ` 환경으로 다시 띄워 확인한다. `Asia/Seoul` 32,400, `America/New_York`의 1월 −18,000·7월 −14,400이다.
  9. `monotonic_raw`를 이어 읽으면 줄지 않는다.

### ⑪ 프로세스 실행 (SEC-3)

- `process::Spawn`
  - `Spawn::new(program: &Path) -> Result<Spawn>`: 절대 경로만 받고 NUL이 없어야 한다. `posix_spawnp`(PATH 탐색)는 쓰지 않는다.
  - `arg(&OsStr)`·`args(…)`: NUL이 없는 인자만 더한다. NUL이 있으면 `Invalid`다. `argv[0]`은 `program` 경로다.
  - `env(key: &OsStr, value: &OsStr)`
    - 환경은 비어 있고 더한 변수만 넘긴다.
    - 키는 비어 있지 않고 `=`·NUL이 없어야 하며, 값에는 NUL이 없어야 한다. 같은 키를 두 번 주면 `Invalid`다.
  - `cwd(&Path)`: NUL이 없는 절대 경로만 받는다. `posix_spawn_file_actions_addchdir_np`로 바꾼다.
  - `stdin`·`stdout`·`stderr(Io)`: `Io::Null`(기본), `Io::Pipe`, `Io::Inherit`, `Io::Fd(OwnedFd)`.
  - `keep_fd(fd: OwnedFd, target: i32)`: 3 ≤ `target` ≤ 63. 대상 번호가 겹치면 `Invalid`다.
  - 한도: 인자 4,096개, 환경 변수 256개, 인자와 환경의 바이트 합 512 KiB. 넘으면 `Limit`다.
- `spawn(self) -> Result<Child>`
  - 속성: `POSIX_SPAWN_CLOEXEC_DEFAULT | POSIX_SPAWN_SETPGROUP`(그룹 0, 곧 자식 PID) `| POSIX_SPAWN_SETSIGMASK`(빈 마스크) `| POSIX_SPAWN_SETSIGDEF`(1~31 중 `SIGKILL`·`SIGSTOP`을 뺀 모두).
  - 파일 동작
    - `Null`: `/dev/null`을 `addopen`한다(0은 `O_RDONLY`, 1·2는 `O_WRONLY`).
    - `Pipe`: `std::io::pipe`로 만든 자식 쪽 끝을 `adddup2`한다.
    - `Inherit`: 같은 번호를 `addinherit_np`한다.
    - `Fd`·`keep_fd`: `adddup2`한다. 원래 번호가 자기 대상 번호와 같으면 `addinherit_np`한다.
    - 파일 동작은 차례대로 돌므로, 원래 번호가 다른 항목의 대상 번호(0·1·2·`keep_fd` 대상)와 겹치면 부모에서 먼저 `fcntl(F_DUPFD_CLOEXEC, 64)`로 64 이상 번호에 복제해 그 번호를 쓴다.
  - spawn이 끝나면 부모는 자식에게 준 fd(파이프의 자식 쪽 끝, `Io::Fd`, `keep_fd`, 위 복제본)를 닫는다.
  - 속성·파일 동작 객체는 성공과 실패 모두에서 `destroy`한다. `posix_spawn`이 돌려준 값이 0이 아니면 `Os { call: "posix_spawn", errno: 값 }`이다.
- `Child`
  - `pid()`, `stdin`·`stdout`·`stderr`(`Option<PipeWriter>`·`Option<PipeReader>`, 꺼내 쓸 수 있다)
  - `try_wait() -> Result<Option<ExitStatus>>`(`WNOHANG`), `wait() -> Result<ExitStatus>`
  - `ExitStatus`는 `Exited(i32)`·`Signaled(i32)`다.
  - `signal(Signal)`: `kill`. 거둔 뒤에는 `Invalid`다(PID 재사용 방지).
  - `signal_group(Signal)`: `killpg(pid)`. 자식이 만든 프로세스 그룹 전체에 보낸다.
    - 거둔 뒤에는 `Invalid`다. 그룹이 비면 그 ID가 다른 프로세스에 다시 쓰일 수 있다.
    - 자식이 스스로 끝난 뒤 남은 그룹을 정리하는 일은 M6에서 거두지 않고 끝남을 확인하는 방법(`waitid`의 `WNOWAIT`)으로 다룬다.
  - Drop은 신호도 거두기도 하지 않는다. 거두기는 호출자 몫이다(`wait`·⑫의 `wait_timeout`).
- `Signal`: `Hup`·`Int`·`Quit`·`Kill`·`Term`·`Chld`·`Usr1`·`Usr2`. 번호는 ABI 대조로 확인한다.
- 완료 조건
  1. ABI 대조가 spawn 플래그, 신호 번호, `waitpid` 옵션 값을 확인한다. 종료 상태 해석은 단위 시험으로 확인한다.
  2. `/usr/bin/env`를 변수 없이 띄우면 출력이 비고, `env("A", "1")`이면 `A=1`과 줄바꿈뿐이다.
  3. 부모가 `FD_CLOEXEC`이 없는 fd를 열어 두어도 자식에 열린 fd는 0·1·2와 `keep_fd` 대상뿐이다.
  4. 자식의 프로세스 그룹 ID가 자식 PID와 같다.
  5. 부모가 `SIGPIPE`를 무시해도 자식은 기본 동작을 받는다: 읽는 쪽을 닫은 파이프에 계속 쓰는 자식이 `Signaled(13)`로 끝난다.
  6. 상대 경로·NUL·환경 키 위반·한도 초과는 자식을 띄우지 않고 `Invalid`나 `Limit`다. 없는 실행 파일은 `Os`(`ENOENT`)다.
  7. `signal_group(Term)`이 자식과 그 자식(같은 그룹)을 모두 끝낸다.
  8. 거둔 뒤 `signal`·`signal_group`은 `Invalid`다.
  9. 원래 번호와 대상 번호가 엇갈린 `keep_fd` 둘(3→4, 4→3)이 자식에서 서로 바뀐 채 보인다.

### ⑫ poll·시그널 자기 파이프·제한 시간 대기

- `poll::poll(items: &mut [PollItem], timeout: Option<Duration>) -> Result<usize>`
  - `PollItem::new(fd: BorrowedFd, read: bool, write: bool)`. 결과는 `readable()`·`writable()`·`hangup()`·`error()`로 읽는다.
  - `POLLNVAL`이 나오면 `Invalid`다. 항목은 4,096개까지, 제한 시간은 `i32::MAX` 밀리초까지다(밀리초로 올림).
  - `EINTR`이면 `monotonic_raw`로 잰 남은 시간으로 다시 부른다.
- `signal::SignalPipe::install(signals: &[Signal]) -> Result<&'static SignalPipe>`
  - 프로세스에 한 번만 설치한다. 두 번째 호출은 `Invalid`다.
  - 처리기를 거는 도중 `sigaction`이 실패하면 그 오류를 돌려준다. 파이프와 이미 건 처리기는 남고 다시 설치할 수 없으므로, 호출자는 이 실패를 시작 단계의 치명적 오류로 다룬다.
  - 받을 수 있는 신호는 `Chld`·`Int`·`Term`·`Hup`·`Usr1`·`Usr2`이고, 나머지는 `Invalid`다.
  - 파이프 두 끝은 `O_NONBLOCK`·`FD_CLOEXEC`이다. 쓰기 끝은 전역 `AtomicI32`에 두고 닫지 않는다.
  - 받은 신호는 전역 `AtomicU32` 비트 집합(신호마다 한 비트)에 표시하고, 파이프는 깨우기에만 쓴다. 쓰기 끝과 비트 집합은 처리기를 걸기 전에 준비한다.
  - 처리기
    - errno를 저장했다가 되돌린다.
    - 비트를 `fetch_or`로 켜고 깨우기 바이트 하나를 쓰기 끝에 `write`한다. 파이프가 가득 차면 버린다(깨우기는 합쳐져도 된다).
    - 처리기 안에서는 원자 연산과 `write`·`__error`만 쓴다(비동기 신호 안전).
  - `sigaction` 플래그는 `SA_RESTART`이고, `SIGCHLD`에는 `SA_NOCLDSTOP`을 더한다.
  - `fd() -> BorrowedFd<'static>`: poll에 넣는 읽기 끝.
  - `clear_wake(&self) -> Result<()>`: 깨우기 바이트를 `EAGAIN`까지 읽어 버린다.
  - `pending(&self) -> Vec<Signal>`(지우지 않음), `take(&self, Signal) -> bool`(그 비트를 지우고 켜져 있었는지), `take_all(&self) -> Vec<Signal>`
  - 쓰는 차례: poll로 깨면 `clear_wake` 뒤 `take`·`take_all`로 가져간다. 같은 신호가 여러 번 와도 하나로 합쳐진다.
  - 읽기 끝을 기다리는 쪽은 한 번에 하나다(단일 소비자). `wait_timeout`도 그 소비자가 부른다. 여러 스레드가 함께 기다리면 한쪽이 깨우기를 먼저 읽어 다른 쪽이 제한 시간까지 기다릴 수 있다.
- `Child::wait_timeout(&mut self, pipe: &SignalPipe, timeout: Duration) -> Result<Option<ExitStatus>>`
  - `try_wait` → `poll(pipe.fd(), 남은 시간)` → `clear_wake`를 끝날 때까지 되풀이한다.
  - 신호 비트는 지우지 않는다(`Chld` 포함). 돌아갈 때 켜진 비트가 있으면 깨우기 바이트를 하나 다시 써서, 파이프를 기다리는 다른 쪽이 신호를 놓치지 않게 한다.
  - `SIGCHLD`는 어느 자식이 끝났는지 알려 주지 않는다. 자식이 여럿이면 `Chld`를 가져간 쪽이 모든 자식에 `try_wait`을 부른다.
  - 시간이 다 되면 `None`이다. `Chld`를 설치하지 않은 파이프면 `Invalid`다.
- 완료 조건
  1. ABI 대조가 `pollfd`·`sigaction`의 크기와 필드 위치, `POLL*`·`SA_*`·`O_NONBLOCK`·`F_SETFL` 값을 확인한다.
  2. 빈 파이프를 50ms 제한으로 poll하면 0을 돌려주고, 걸린 시간은 45ms 이상 500ms 미만이다. 쓴 파이프는 읽기 가능이고, 쓰기 끝을 닫으면 `hangup`이다.
  3. 설치 시험은 따로 된 통합 시험 파일(별도 프로세스)에서 한다.
     - 자기 자신에게 `Usr1`을 보내면 fd가 읽기 가능해지고 `take(Usr1)`이 참이다.
     - `wait_timeout`을 거친 뒤에도 그 전에 온 `Usr1`의 비트와 깨우기가 남는다.
     - 두 번째 설치와 `Kill` 설치는 `Invalid`다.
  4. `/bin/sleep 5`를 100ms 제한으로 기다리면 `None`이다. 이어서 `signal(Kill)` 뒤 1초 제한으로 기다리면 `Some(Signaled(9))`다.

### ⑬ 상대 신원·잠금·프로세스 계보 (SEC-7)

- `peer::identity(sock: BorrowedFd) -> Result<Peer>`
  - `Peer { uid: u32, gid: u32, pid: i32, pid_version: i32 }`
  - `getpeereid`로 uid·gid를 얻는다.
  - `getsockopt(SOL_LOCAL, LOCAL_PEERPID)`로 pid를 얻는다. 길이는 4여야 한다.
  - `getsockopt(SOL_LOCAL, LOCAL_PEERTOKEN)`으로 감사 토큰을 얻는다. 길이는 32여야 한다.
  - 토큰은 libbsm(`#[link(name = "bsm")]`)의 `audit_token_to_pid`·`audit_token_to_pidversion`·`audit_token_to_euid`로만 푼다.
  - 토큰의 pid가 `LOCAL_PEERPID`와 같고, 토큰의 euid가 `getpeereid`의 uid와 같아야 한다. 다르거나 길이가 틀리면 `Invalid`다.
  - 신원은 접속한 순간의 상대 프로세스다(fd를 넘겨받은 프로세스가 아니다).
  - cdhash 확인은 M5(데몬)에서 Security 프레임워크로 만든다(`docs/research/posix.md` 5.3).
- `fs::ensure_private_dir(parent: &Dir, rel: &Path) -> Result<Dir>`: 소켓 폴더 확인
  - `mkdirat` 0700으로 만들고, 이미 있으면(`EEXIST`) 그대로 쓴다.
  - `open_dir`로 연다. 연 fd를 `fstat`해 폴더이고 소유자가 `geteuid()`이며 `mode & 0o077 == 0`이어야 한다. 아니면 `Invalid`다.
- `lock::LockFile`
  - `try_exclusive(dir: &Dir, rel) -> Result<Option<LockFile>>`, `try_shared(…)`, `exclusive(…)`(막힘, `EINTR` 재시도)
  - `open_or_create`로 연 뒤 `flock`한다. 막혀 있으면(`EWOULDBLOCK`) `Ok(None)`이다.
  - Drop에서 닫아 푼다.
- `lineage::proc_info(pid: i32) -> Result<Option<ProcInfo>>`
  - `sysctl {CTL_KERN, KERN_PROC, KERN_PROC_PID, pid}`로 `kinfo_proc` 버퍼(정렬 맞춤)를 채운다.
  - `sysctl`이 실패하면 `Os`다. 성공한 뒤 돌려받은 길이가 0이면 `None`(없는 프로세스)이고, 구조체 크기와 다르면 `Invalid`다.
  - `ProcInfo { pid: i32, ppid: i32, start: (i64, i32) }`. `start`는 (초, 마이크로초)다.
- `lineage::ancestors(pid: i32, max_depth: usize) -> Result<Lineage>`
  - `ancestors_with(pid, max_depth, query)`가 조회 함수를 받아 같은 판정을 한다(합성 계보 시험용). `ancestors`는 `proc_info`를 넘긴다.
  - `Lineage { chain: Vec<ProcInfo>, end: End }`, `End::Root`(pid 1 도달) 또는 `End::Broken(Reason)`
  - 한 단계: 자식 C 조회 → 부모 P(`C.ppid`) 조회 → C 재조회.
    - 재조회한 C의 ppid·시작 시각이 처음과 다르면 `Changed`다.
    - `P.start`가 `C.start`보다 늦으면 `StartOrder`다(PID 재사용).
  - 그 밖의 끊김: 없는 프로세스는 `NotFound`, 조회 오류는 `QueryFailed`, 이미 본 pid는 `Cycle`, `max_depth` 초과는 `TooDeep`이다.
  - `max_depth`는 1~256이고, 밖이면 조회하지 않고 `Invalid`다. 조회가 끊긴 것은 오류가 아니라 `Broken`으로 돌려준다.
- 완료 조건
  1. ABI 대조가 `audit_token_t`(32바이트)와 `kinfo_proc`의 크기, `p_starttime`·`p_pid`·`e_ppid` 위치, `SOL_LOCAL`·`LOCAL_PEERPID`·`LOCAL_PEERTOKEN`·`LOCK_*`·`CTL_KERN`·`KERN_PROC`·`KERN_PROC_PID` 값을 확인한다.
  2. `std::os::unix::net` 소켓 쌍에서 `identity`가 자기 uid를 돌려준다. ⑪로 띄운 다른 프로세스가 접속하면 그 프로세스의 pid를 돌려준다.
  3. `ensure_private_dir`: 권한 0755인 기존 폴더는 `Invalid`이고, 링크와 일반 파일은 `open_dir`에서 `Os`(`ELOOP`·`ENOTDIR`)로 실패한다. 어느 경우에도 `Dir`을 돌려주지 않는다.
  4. `LockFile`
     - 같은 파일에 `try_exclusive`를 두 번 하면 두 번째는 `None`이고, 첫 잠금을 놓으면 다시 성공한다.
     - ⑪로 띄운 자식에는 잠금 fd가 새지 않는다.
  5. 계보
     - 자기 pid의 `ancestors`는 `Root`로 끝나고 첫 원소가 자기 pid다.
     - 없는 pid는 `Broken(NotFound)`다.
     - `max_depth` 0과 257은 `Invalid`다.
     - `Changed`·`StartOrder`·`Cycle`·`TooDeep`·`QueryFailed`는 `ancestors_with`의 합성 계보 시험으로 확인한다.

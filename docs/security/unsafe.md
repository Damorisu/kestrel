# unsafe 대장

각 unsafe 사용 지점에서 지켜야 하는 불변식을 한 행씩 적는다.

| 파일 | 함수 | 순번 | 불변식 |
| --- | --- | --- | --- |
| crates/kestrel-sys/src/lib.rs | - | 1 | Darwin __error는 호출 스레드 전용 errno의 정렬된 int 포인터를 반환한다. |
| crates/kestrel-sys/src/lib.rs | errno | 1 | 현재 스레드의 errno 주소를 얻고 다른 스레드에 넘기지 않는다. |
| crates/kestrel-sys/src/lib.rs | errno | 2 | 직전에 받은 유효한 스레드 지역 int 한 개만 즉시 읽는다. |
| crates/kestrel-sys/src/lib.rs | clear_errno | 1 | 현재 스레드에 살아 있는 errno 주소만 얻는다. |
| crates/kestrel-sys/src/lib.rs | clear_errno | 2 | 정렬된 스레드 지역 int 한 개에 0을 즉시 쓴다. |
| crates/kestrel-sys/src/time.rs | - | 1 | arm64 Darwin의 time_t는 i64이며 tm과 timespec 출력 크기와 정렬은 C 탐침과 대조한다. |
| crates/kestrel-sys/src/time.rs | local_offset | 1 | 호출 동안 정렬된 i64와 별개의 독점 56바이트 8정렬 출력을 유지하며 공유 zone 포인터는 읽지 않는다. |
| crates/kestrel-sys/src/time.rs | monotonic_raw | 1 | 호출 동안 이 스레드만 쓰는 8정렬 16바이트 timespec을 넘긴다. |
| crates/kestrel-sys/src/terminal.rs | - | 1 | Darwin arm64의 sigset_t는 u32다. getpgrp와 tcsetpgrp는 정수만 주고받으며 호출자 메모리 주소를 받지 않는다. |
| crates/kestrel-sys/src/terminal.rs | mask | 1 | 호출 동안 서로 다른 정렬된 지역 u32 둘을 읽기와 쓰기로 넘긴다. 호출 스레드의 마스크만 바뀐다. |
| crates/kestrel-sys/src/random.rs | - | 1 | Darwin getentropy는 size_t 길이만큼만 쓰고 포인터를 보관하지 않는다. |
| crates/kestrel-sys/src/random.rs | fill | 1 | 호출 내내 독점한 1~256바이트 가변 조각의 시작과 정확한 길이를 넘긴다. |
| crates/kestrel-sys/src/tests.rs | - | 1 | umask는 정수 mode_t만 받아 커널의 생성 마스크를 변경하며 사용자 메모리에 접근하지 않는다. 전용 자식에서만 부른다. |
| crates/kestrel-sys/src/fs.rs | - | 1 | arm64 Darwin ABI의 mode_t는 u16, 가변 모드는 unsigned int다. geteuid는 호출 프로세스의 유효 UID만 반환한다. fsync는 정수 fd로 커널에 동기화만 요청하며 사용자 메모리를 받지 않는다. |
| crates/kestrel-sys/src/fs.rs | open_fd | 1 | 호출 내내 불변인 NUL 종단 바이트열과 유효한 부모 또는 AT_FDCWD를 쓰며 모드는 c_uint로 전달한다. |
| crates/kestrel-sys/src/fs.rs | open_fd | 2 | 성공한 openat의 새 fd를 외부에 노출하기 전에 한 번만 소유한다. |
| crates/kestrel-sys/src/fs.rs | regular | 1 | fd를 소유한 채 호출 동안 독점한 8정렬 144바이트 stat에만 출력한다. |
| crates/kestrel-sys/src/fs.rs | create_dir | 1 | 부모 fd를 유지하면서 호출 내내 불변인 NUL 종단 한 성분과 u16 모드를 넘긴다. |
| crates/kestrel-sys/src/fs.rs | remove | 1 | 부모 fd와 NUL 종단 이름을 호출이 끝날 때까지 유지하고 바이트를 수정하지 않는다. |
| crates/kestrel-sys/src/fs.rs | move_to | 1 | 두 부모 fd와 두 NUL 종단 이름을 배타적 이동 호출 내내 유지하며 이름은 읽기 전용이다. |
| crates/kestrel-sys/src/fs.rs | move_to | 2 | 두 부모 fd와 두 불변 NUL 종단 바이트열은 renameat이 돌아올 때까지 살아 있다. |
| crates/kestrel-sys/src/fs.rs | entries_through | 1 | 호출 동안 새로 연 폴더 fd와 ABI 대조한 요청 구조체를 유지하고, 독점한 버퍼의 시작과 정확한 길이를 넘긴다. 커널은 그 안에만 쓰고 포인터를 보관하지 않으며, 결과는 길이를 확인하며 바이트로만 읽는다. |
| crates/kestrel-sys/src/fs.rs | stat_at | 1 | 부모와 불변 NUL 종단 이름을 유지하며 독점 8정렬 144바이트 stat에만 출력한다. |
| crates/kestrel-sys/src/process/native.rs | - | 1 | Darwin arm64 선언은 C 원형을 따른다. kill과 killpg는 정수 두 개만 받고 호출자 메모리 주소를 받지 않는다. |
| crates/kestrel-sys/src/process/native.rs | configured | 1 | 정렬된 지역 핸들 한 개에만 쓰며 성공해야 소유권을 받는다. |
| crates/kestrel-sys/src/process/native.rs | configured | 2 | 초기화된 속성을 단독 대여하며 플래그는 값으로 전달한다. |
| crates/kestrel-sys/src/process/native.rs | configured | 3 | 이 스레드의 유효한 속성 한 개만 수정하고 그룹은 정수다. |
| crates/kestrel-sys/src/process/native.rs | configured | 4 | 속성은 단독 소유하고 정렬된 빈 신호 집합 한 개를 호출 중 읽기만 한다. |
| crates/kestrel-sys/src/process/native.rs | configured | 5 | 단독 소유 속성과 별개의 지역 u32 집합 한 개가 호출 동안 유효하며 값이 복사된다. |
| crates/kestrel-sys/src/process/native.rs | drop | 1 | 성공한 초기화마다 공유하지 않은 속성을 마지막 사용 뒤 한 번 해제한다. |
| crates/kestrel-sys/src/process/native.rs | new | 1 | 스레드 전용의 정렬된 포인터 한 개에 쓰고 성공한 핸들만 감싼다. |
| crates/kestrel-sys/src/process/native.rs | new | 2 | 동작 객체를 독점하며 대여한 NUL 종단 경로가 복사되는 동안 유효하다. |
| crates/kestrel-sys/src/process/native.rs | null | 1 | 유효한 동작 객체를 독점하고 정적 NUL 종단 경로를 읽기만 한다. |
| crates/kestrel-sys/src/process/native.rs | inherit | 1 | 초기화된 동작 객체 하나를 독점하며 fd는 정수로만 전달한다. |
| crates/kestrel-sys/src/process/native.rs | dup | 1 | 초기화된 동작 객체 하나만 단독 수정하며 두 번호는 값이다. |
| crates/kestrel-sys/src/process/native.rs | drop | 2 | 초기화한 동작 객체를 공유하지 않고 마지막 대여 뒤 한 번 해제한다. |
| crates/kestrel-sys/src/process/native.rs | launch | 1 | 지역 pid 한 개만 쓰며 초기화된 두 핸들과 NULL로 끝난 두 포인터 배열 및 모든 NUL 종단 문자열은 호출이 끝날 때까지 공유 변경 없이 살아 있다. |
| crates/kestrel-sys/src/process/native.rs | duplicate | 1 | 소유자가 유지하는 fd에 정수 하한을 가변 인자 int로 넘기며 포인터 인자는 없다. |
| crates/kestrel-sys/src/process/native.rs | duplicate | 2 | 성공한 복제 호출이 반환한 새 fd를 다른 스레드에 노출하기 전에 한 번만 소유한다. |
| crates/kestrel-sys/src/process/native.rs | wait | 1 | 현재 스레드가 독점한 정렬된 지역 int 한 개에만 쓰며 호출 이후 주소를 보관하지 않는다. |
| crates/kestrel-sys/src/process/native.rs | has_ended | 1 | ABI 시험으로 크기와 정렬을 대조한 지역 siginfo 한 개에만 쓰며 호출 이후 주소를 보관하지 않는다. |
| crates/kestrel-sys/src/process/tests.rs | only_requested_fds | 1 | 시험에서 소유한 열린 fd의 복제 하한을 int로 넘기며 포인터를 넘기지 않는다. |
| crates/kestrel-sys/src/process/tests.rs | only_requested_fds | 2 | 성공한 복제 결과는 독립된 새 fd이며 다른 스레드에 넘기지 않고 한 번만 감싼다. |
| crates/kestrel-sys/src/process/tests.rs | output | 1 | 지역 변수로 소유한 파이프에 F_SETFL 정수 플래그만 넘기며 포인터를 넘기지 않는다. |
| crates/kestrel-sys/src/abi.rs | - | 1 | sigaction의 첫 필드는 Darwin의 단일 int 인자 C 처리기 주소이며 정적 함수만 넣는다. |
| crates/kestrel-sys/src/poll.rs | - | 1 | Darwin poll의 항목은 ABI 시험으로 대조한 구조체이고 개수는 nfds_t다. 포인터를 받는 호출은 비공개다. |
| crates/kestrel-sys/src/poll.rs | poll | 1 | 호출 동안 독점한 정렬된 Vec의 초기화된 원소 수만 넘긴다. 최대 4096개이고 0개면 역참조하지 않는다. 모든 fd 대여가 호출 뒤까지 유지된다. |
| crates/kestrel-sys/src/signal.rs | - | 1 | Darwin의 가변 인자 fcntl, sigaction과 write를 C 규약으로 선언하며 포인터와 가변 인자 호출은 모두 비공개다. |
| crates/kestrel-sys/src/signal.rs | wake | 1 | 정적 수명의 한 바이트를 동기적으로 읽기만 한다. 원자로 게시한 쓰기 fd와 읽기 끝은 닫지 않는다. |
| crates/kestrel-sys/src/signal.rs | receive | 1 | C 규약의 정적 함수로 신호 번호 한 개만 받는다. 공유 상태는 수명이 프로세스 전체인 원자 값이며 초기화 뒤 설치한다. |
| crates/kestrel-sys/src/signal.rs | receive | 2 | __error는 중단된 스레드의 정렬된 errno 주소를 반환하며 처리기 밖으로 넘기지 않는다. |
| crates/kestrel-sys/src/signal.rs | receive | 3 | 해당 스레드에 유효한 errno int 하나를 즉시 복사한다. |
| crates/kestrel-sys/src/signal.rs | receive | 4 | 같은 스레드의 유효한 errno 주소에 저장해 둔 int 하나만 복원한다. |
| crates/kestrel-sys/src/signal.rs | install | 1 | 설치 스레드가 소유한 열린 파이프에 F_SETFL이 요구하는 int만 넘긴다. |
| crates/kestrel-sys/src/signal.rs | install | 2 | 게시 전 단독 소유한 fd에 F_SETFD가 요구하는 int를 넘기며 포인터가 없다. |
| crates/kestrel-sys/src/signal.rs | install | 3 | ABI 대조한 정렬된 지역 구조체를 호출 동안 빌려 주고 이전 값 출력은 null이다. 복사되는 처리기와 원자 상태는 모든 스레드에서 프로세스 종료까지 유효하다. |
| crates/kestrel-sys/src/fs.rs | ensure_private_dir | 1 | 열린 폴더를 호출 동안 유지하며 단독 지역 Stat의 정렬된 144바이트에만 쓴다. |
| crates/kestrel-sys/src/fs.rs | copy_metadata | 1 | 호출 동안 살아 있는 열린 두 파일 fd와 NULL 상태 및 ABI 대조한 COPYFILE_METADATA만 넘긴다. |
| crates/kestrel-sys/src/lock.rs | - | 1 | flock은 정수 fd와 연산만 받고 커널 잠금만 조작하며 사용자 포인터가 없다. |
| crates/kestrel-sys/src/peer.rs | - | 1 | Darwin socklen_t는 u32다. libbsm의 pid, pidversion, euid 변환은 각각 32바이트 토큰을 값으로 받아 복사본에서 정수만 반환한다. |
| crates/kestrel-sys/src/peer.rs | identity | 1 | 빌린 소켓과 서로 겹치지 않는 지역 u32 두 개를 호출 동안 유지하고 이 스레드만 쓴다. |
| crates/kestrel-sys/src/peer.rs | identity | 2 | 빌린 소켓에 대해 지역 i32의 크기 4를 지역 u32에 넣고 두 변수의 독점 쓰기 주소를 호출 동안 제공한다. |
| crates/kestrel-sys/src/peer.rs | identity | 3 | 지역 토큰은 정렬 4인 32바이트다. 호출마다 그 크기로 초기화한 별도 u32와 토큰을 호출 중 단독 보유한다. |
| crates/kestrel-sys/src/lineage.rs | - | 1 | Darwin sysctl의 이름 개수는 u32, 바이트 길이는 usize이고 출력은 호출자가 가진 버퍼의 주소다. proc_pidpath의 버퍼 길이는 u32다. 둘 다 C 원형과 대조한다. |
| crates/kestrel-sys/src/lineage.rs | proc_info | 1 | 지역 i32 배열 길이 4와 정렬 8인 648바이트 출력 및 그 크기를 담은 usize를 호출 동안 독점한다. 새 값은 null과 길이 0이다. |
| crates/kestrel-sys/src/lineage.rs | program | 1 | 지역 4,096바이트 버퍼의 독점 주소와 그 길이를 호출 동안만 넘긴다. 돌려준 길이는 양수이고 버퍼 안일 때만 쓴다. |
| crates/kestrel-sys/src/lineage.rs | arguments | 1 | 지역 i32 배열 길이 3과 1 MiB 버퍼 및 그 길이를 담은 usize를 호출 동안 독점한다. 새 값은 null과 길이 0이고, 돌려준 길이가 버퍼 안일 때만 읽는다. |
| crates/kestrel-sys/src/memory.rs | - | 1 | Darwin sysctlbyname의 이름은 널로 끝나는 C 문자열, 바이트 길이는 usize이고 출력은 호출자가 가진 버퍼의 주소다. C 원형과 대조한다. |
| crates/kestrel-sys/src/memory.rs | pressure | 1 | 정적 C 문자열과 지역 i32 하나 및 그 크기 4를 담은 usize를 호출 동안 독점한다. 새 값은 null과 길이 0이고, 돌려준 길이가 4일 때만 값을 쓴다. |
| crates/kestrel-sys/src/apple/mod.rs | - | 1 | 풀 토큰은 불투명 포인터이며 retain은 살아 있는 객체와 동일한 비널 객체를 반환한다. 런타임 함수는 C-unwind ABI다. |
| crates/kestrel-sys/src/apple/mod.rs | drop | 1 | 외부에 넘기지 않은 지역 풀의 토큰을 push한 스레드에서 역순으로 한 번만 pop한다. |
| crates/kestrel-sys/src/apple/mod.rs | drop | 2 | Owned 하나가 갖는 +1을 같은 스레드에서 정확히 한 번 반납한다. |
| crates/kestrel-sys/src/apple/mod.rs | pool | 1 | push의 토큰은 지역 가드에만 보관하며 콜백에는 공유 참조만 넘긴다. |
| crates/kestrel-sys/src/apple/mod.rs | retain | 1 | 유효한 대여 중인 비널 객체에 +1을 얻어 새 Owned 하나에 넘긴다. |
| crates/kestrel-sys/src/apple/message.rs | - | 1 | 런타임 조회는 NUL 종단 이름을 받고 두 메시지 심볼은 고정 형으로 바꾼 뒤에만 호출한다. |
| crates/kestrel-sys/src/apple/message.rs | - | 2 | 원래 메시지 심볼은 인자와 반환이 없는 C-unwind 주소로만 취급한다. |
| crates/kestrel-sys/src/apple/message.rs | selector | 1 | 정적 C 문자열로 등록한 셀렉터는 런타임이 계속 보유한다. |
| crates/kestrel-sys/src/apple/message.rs | class | 1 | 정적 C 문자열로 조회하며 등록되지 않은 클래스의 nil을 거부한다. |
| crates/kestrel-sys/src/apple/message.rs | with_rect | 1 | valueWithRect:의 고정 C-unwind 형은 id, SEL, CGRect → id다. |
| crates/kestrel-sys/src/apple/message.rs | with_rect | 2 | objc_msgSend 주소를 valueWithRect:의 arm64 고정 형으로만 변환한다. |
| crates/kestrel-sys/src/apple/message.rs | with_rect | 3 | NSValue 클래스와 C 배치 Rect를 넘기고 +0은 지역 풀 안에서만 빌린다. |
| crates/kestrel-sys/src/apple/message.rs | with_range | 1 | valueWithRange:의 고정 C-unwind 형은 id, SEL, NSRange → id다. |
| crates/kestrel-sys/src/apple/message.rs | with_range | 2 | objc_msgSend 주소를 valueWithRange:의 arm64 고정 형으로만 변환한다. |
| crates/kestrel-sys/src/apple/message.rs | with_range | 3 | NSValue 클래스와 합을 확인한 Range16을 넘기고 +0은 지역 풀 안에서만 빌린다. |
| crates/kestrel-sys/src/apple/message.rs | rect | 1 | rectValue의 고정 C-unwind 형은 id, SEL → CGRect다. |
| crates/kestrel-sys/src/apple/message.rs | rect | 2 | objc_msgSend 주소를 rectValue의 arm64 고정 형으로만 변환한다. |
| crates/kestrel-sys/src/apple/message.rs | rect | 3 | Rect를 포장한 살아 있는 비널 NSValue에서만 읽는다. |
| crates/kestrel-sys/src/apple/message.rs | range | 1 | rangeValue의 고정 C-unwind 형은 id, SEL → NSRange다. |
| crates/kestrel-sys/src/apple/message.rs | range | 2 | objc_msgSend 주소를 rangeValue의 arm64 고정 형으로만 변환한다. |
| crates/kestrel-sys/src/apple/message.rs | range | 3 | Range16을 포장한 살아 있는 비널 NSValue에서만 읽는다. |
| crates/kestrel-sys/src/apple/message.rs | super_identity | 1 | self의 고정 C-unwind 형은 objc_super 포인터, SEL → id다. |
| crates/kestrel-sys/src/apple/message.rs | super_identity | 2 | objc_msgSendSuper 주소를 self의 arm64 고정 형으로만 변환한다. |
| crates/kestrel-sys/src/apple/message.rs | super_identity | 3 | 살아 있는 NSValue와 조상 NSObject로 초기화한 지역 Super를 호출 동안 독점한다. |
| crates/kestrel-sys/src/apple/tests.rs | - | 1 | 약한 참조 슬롯은 id 포인터이며 loadWeakRetained는 nil 또는 +1 객체를 반환한다. |
| crates/kestrel-sys/src/apple/tests.rs | new | 1 | 주소가 고정된 빈 힙 슬롯에 살아 있는 객체를 등록한다. |
| crates/kestrel-sys/src/apple/tests.rs | assert_last_owner | 1 | 등록한 슬롯에서 +1을 얻어 별도 Owned로 한 번 반납한다. |
| crates/kestrel-sys/src/apple/tests.rs | assert_last_owner | 2 | 마지막 소유권 반납 뒤에도 슬롯은 유효하며 nil을 확인한다. |
| crates/kestrel-sys/src/apple/tests.rs | drop | 1 | 초기화한 슬롯을 같은 주소에서 한 번 파기한 뒤 사용하지 않는다. |
| crates/kestrel-sys/src/apple/class.rs | - | 1 | arm64 런타임의 BOOL과 포인터 폭을 따르며 IMP는 arm64에서 포인터 한 개이며 호출은 등록한 형으로만 한다. |
| crates/kestrel-sys/src/apple/class.rs | drop | 1 | 등록 전 쌍만 가드에 남아 한 번 폐기한다. |
| crates/kestrel-sys/src/apple/class.rs | register | 1 | 등록된 NSObject 또는 NSView와 NUL 종결 이름을 주고 미등록 쌍을 독점한다. |
| crates/kestrel-sys/src/apple/class.rs | register | 2 | 등록 전 포인터 크기와 정렬 지수 3으로 슬롯을 추가한다. |
| crates/kestrel-sys/src/apple/class.rs | register | 3 | 등록 전 각 선택자에 SDK와 대조한 부호화와 같은 형의 고정 C 콜백을 전달한다. |
| crates/kestrel-sys/src/apple/class.rs | register | 4 | 종결된 고정 이름으로 영속 프로토콜을 조회한다. |
| crates/kestrel-sys/src/apple/class.rs | register | 5 | 비널 프로토콜을 미등록 클래스에만 추가한다. |
| crates/kestrel-sys/src/apple/class.rs | register | 6 | 모든 추가 성공 후 한 번 등록하고 폐기 가드를 잊는다. |
| crates/kestrel-sys/src/apple/class.rs | slot | 1 | 등록된 클래스에서 고정 이름의 포인터 슬롯만 찾는다. |
| crates/kestrel-sys/src/apple/class.rs | slot | 2 | 영속하는 비널 ivar의 오프셋을 얻는다. |
| crates/kestrel-sys/src/apple/class.rs | dealloc | 1 | 해제 중인 인스턴스의 정렬된 슬롯에서 상태를 꺼내며 먼저 nil을 쓴다. |
| crates/kestrel-sys/src/apple/class.rs | dealloc | 2 | 비널 상태는 이 슬롯에만 넘긴 Box이며 중복 회수하지 않는다. |
| crates/kestrel-sys/src/apple/class.rs | dealloc | 3 | super의 함수 포인터는 지역 구조체와 선택자를 받으며 반환값이 없다. |
| crates/kestrel-sys/src/apple/class.rs | dealloc | 4 | super 메시지는 C-unwind와 반환값 없는 dealloc 형을 쓴다. |
| crates/kestrel-sys/src/apple/class.rs | dealloc | 5 | 살아 있는 수신자와 직접 부모를 담은 지역 구조체를 넘긴 뒤 객체를 쓰지 않는다. |
| crates/kestrel-sys/src/apple/class.rs | instance | 1 | new의 함수 포인터는 객체와 선택자를 받고 객체를 반환한다. |
| crates/kestrel-sys/src/apple/class.rs | instance | 2 | new는 인자 없이 객체를 반환하는 C-unwind 메시지다. |
| crates/kestrel-sys/src/apple/class.rs | instance | 3 | 등록한 대리자·뷰·탐침 클래스에서 받은 비널 +1만 Owned로 옮긴다. |
| crates/kestrel-sys/src/apple/class.rs | instance | 4 | 새 인스턴스의 빈 포인터 슬롯에 독점 Box를 한 번 이전한다. |
| crates/kestrel-sys/src/apple/queue.rs | - | 1 | 메인 큐 심볼은 주소만 쓰며 dispatch_time·dispatch_async_f·dispatch_after_f는 SDK 원형과 대조하고 작업 함수는 C ABI로 문맥 하나를 받는다. |
| crates/kestrel-sys/src/apple/queue.rs | get | 1 | 인자 없는 pthread_main_np의 int 결과가 1일 때만 표지를 만든다. |
| crates/kestrel-sys/src/apple/queue.rs | dispatch | 1 | 영속 메인 큐에 F의 Box를 넘기고 같은 F의 콜백을 한 번 예약한다. |
| crates/kestrel-sys/src/apple/queue.rs | later | 1 | 1시간 이하로 확인한 나노초 간격을 DISPATCH_TIME_NOW(0)에 더해 시각 값만 계산한다. |
| crates/kestrel-sys/src/apple/queue.rs | later | 2 | 메인 스레드 표지(&Main)로 호출하며 영속 메인 큐에 F의 Box를 넘기고 같은 F의 콜백을 지정 시각에 한 번 예약한다. |
| crates/kestrel-sys/src/apple/queue.rs | run | 1 | 메인 스레드 확인 뒤 한 번 호출되는 작업에서 예약한 동일 형의 Box를 복원한다. |
| crates/kestrel-sys/tests/ax.rs | - | 1 | 메시지 함수 주소를 담는 형이며 고정 인자 형으로 바꾼 뒤에만 부른다. |
| crates/kestrel-sys/tests/ax.rs | - | 2 | Objective-C 런타임의 공개 함수를 SDK 선언과 같은 형으로 선언한다. |
| crates/kestrel-sys/tests/ax.rs | selector | 1 | NUL로 끝나는 고정 이름으로 선택자를 등록한다. |
| crates/kestrel-sys/tests/ax.rs | class | 1 | NUL로 끝나는 고정 이름으로 AppKit 클래스를 찾는다. |
| crates/kestrel-sys/tests/ax.rs | get | 1 | 시험 메시지는 무인자 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | get | 2 | 메시지 주소를 무인자 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | get | 3 | 풀 안에서 조회한 객체와 시험이 유지한 객체만 쓴다. |
| crates/kestrel-sys/tests/ax.rs | number | 1 | 시험 메시지는 무인자 NSUInteger 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | number | 2 | 메시지 주소를 무인자 NSUInteger 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | number | 3 | 비널 배열·접근성 객체의 수만 읽는다. |
| crates/kestrel-sys/tests/ax.rs | is | 1 | 시험 메시지는 무인자 BOOL 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | is | 2 | 메시지 주소를 무인자 BOOL 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | is | 3 | 살아 있는 접근성 객체의 상태와 누르기만 부른다. |
| crates/kestrel-sys/tests/ax.rs | turn | 1 | 시험 메시지는 BOOL 인자와 void 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | turn | 2 | 메시지 주소를 BOOL 인자와 void 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | turn | 3 | 살아 있는 접근성 객체의 초점과 펼침만 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | nth | 1 | 시험 메시지는 NSUInteger 인자와 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | nth | 2 | 메시지 주소를 NSUInteger 인자와 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | nth | 3 | 개수보다 작은 순번의 항목만 조회한다. |
| crates/kestrel-sys/tests/ax.rs | line | 1 | 시험 메시지는 NSInteger 인자와 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | line | 2 | 메시지 주소를 NSInteger 인자와 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | line | 3 | 살아 있는 접근성 객체에 글자 자리를 넘긴다. |
| crates/kestrel-sys/tests/ax.rs | lines | 1 | 시험 메시지는 NSInteger 인자와 NSRange 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | lines | 2 | 메시지 주소를 NSInteger 인자와 NSRange 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | lines | 3 | 살아 있는 접근성 객체에 줄 번호를 넘긴다. |
| crates/kestrel-sys/tests/ax.rs | part | 1 | 시험 메시지는 NSRange 인자와 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | part | 2 | 메시지 주소를 NSRange 인자와 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | part | 3 | 살아 있는 접근성 객체에 글의 범위를 넘긴다. |
| crates/kestrel-sys/tests/ax.rs | chosen | 1 | 시험 메시지는 무인자 NSRange 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | chosen | 2 | 메시지 주소를 무인자 NSRange 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | chosen | 3 | 살아 있는 접근성 객체에서 값으로 받는다. |
| crates/kestrel-sys/tests/ax.rs | frame | 1 | 시험 메시지는 무인자 CGRect 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | frame | 2 | 메시지 주소를 무인자 CGRect 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | frame | 3 | 살아 있는 접근성 객체에서 값으로 받는다. |
| crates/kestrel-sys/tests/ax.rs | hit | 1 | 시험 메시지는 CGPoint 인자와 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/ax.rs | hit | 2 | 메시지 주소를 CGPoint 인자와 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/ax.rs | hit | 3 | 살아 있는 내용 뷰에 화면 좌표를 넘긴다. |
| crates/kestrel-sys/tests/ax.rs | text | 1 | 풀 안에서 살아 있는 문자열의 비널 UTF-8 주소를 복사할 동안만 빌린다. |
| crates/kestrel-sys/tests/main_queue.rs | - | 1 | 시험에서 실행 루프와 예외를 일으킬 수 있는 메시지를 C-unwind로 선언한다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 1 | 송신 전용 심볼의 함수 포인터다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 2 | array는 객체를 반환하고 추가 인자가 없다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 3 | objectAtIndex는 NSUInteger 하나를 받고 객체를 반환한다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 4 | 종결된 NSArray 이름을 런타임에 전달한다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 5 | array의 정적 이름으로 선택자를 얻는다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 6 | objectAtIndex의 정적 이름으로 선택자를 얻는다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 7 | array의 반환 형과 인자에 맞춘다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 8 | 인덱스 인자를 포함하는 메시지 형에 맞춘다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 9 | 풀 안에서 NSArray 클래스에 array를 보낸다. |
| crates/kestrel-sys/tests/main_queue.rs | exception | 10 | 자식의 풀 안에서 비널 빈 배열에 범위 예외를 일으키고 복구하지 않는다. |
| crates/kestrel-sys/tests/main_queue.rs | child | 1 | 자식의 메인 스레드에서 작업 예약 후 실행 루프를 구동한다. |
| crates/kestrel-sys/src/apple/cf.rs | - | 1 | CoreFoundation의 사전 콜백·사전·CFRelease·CFRetain·CFString 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/cf.rs | release | 1 | 호출자가 유효한 비널 +1 소유권을 반납할 때만 호출한다. |
| crates/kestrel-sys/src/apple/cf.rs | release | 2 | 호출자로부터 넘겨받은 유효한 비널 CF 객체의 +1을 한 번 반납한다. |
| crates/kestrel-sys/src/apple/cf.rs | from_create | 1 | 호출자가 Create·Copy 결과인 NULL 또는 유효한 +1 소유 포인터만 넘긴다. |
| crates/kestrel-sys/src/apple/cf.rs | drop | 1 | Cf가 소유한 비널 +1 핸들을 마지막 사용 뒤 해당 형의 해제 함수로 정확히 한 번 놓는다. |
| crates/kestrel-sys/src/apple/cf.rs | dictionary | 1 | 호출자가 유효한 비널 CF 키와 값만 넘긴다. |
| crates/kestrel-sys/src/apple/cf.rs | dictionary | 2 | 호출 동안 유효한 같은 길이의 키·값 배열과 표준 CF 사전 콜백 주소로 불변 CFDictionary를 생성한다. 콜백이 키와 값을 보유한다. |
| crates/kestrel-sys/src/apple/cf.rs | dictionary | 3 | CFDictionaryCreate의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/cf.rs | from_get | 1 | 호출자가 Get 결과인 NULL 또는 수명 동안 살아 있는 유효한 포인터만 넘긴다. |
| crates/kestrel-sys/src/apple/cf.rs | retain | 1 | 살아 있는 빌린 비널 CF 객체에 +1 참조를 얻는다. |
| crates/kestrel-sys/src/apple/cf.rs | retain | 2 | CFRetain이 돌려준 비널 +1 결과를 새 Cf 소유권으로 한 번 감싼다. |
| crates/kestrel-sys/src/apple/cf.rs | to_utf8 | 1 | 살아 있는 빌린 비널 CFString의 UTF-16 단위 길이만 읽는다. |
| crates/kestrel-sys/src/apple/cf.rs | to_utf8 | 2 | 살아 있는 비널 CFString의 확인된 범위에서 NULL 측정 또는 독점 가변 슬라이스 길이만큼만 쓰고 지역 CFIndex 한 개에 사용 바이트를 기록한다. |
| crates/kestrel-sys/src/apple/cf.rs | nfc | 1 | 살아 있는 비널 CFString과 기본 할당자 NULL, 길이 제한 0으로 가변 복사본을 만든다. |
| crates/kestrel-sys/src/apple/cf.rs | nfc | 2 | CFStringCreateMutableCopy의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 한 번 소유한다. |
| crates/kestrel-sys/src/apple/cf.rs | nfc | 3 | 독점 소유한 가변 복사본에만 정규화 형식 C를 적용하고 변환이 끝난 뒤 읽는다. |
| crates/kestrel-sys/src/apple/cf.rs | from_utf8_bytes | 1 | 기본 할당자 NULL과 호출 동안 유효한 읽기 전용 바이트 포인터 및 확인된 길이로 새 CFString을 복사 생성한다. |
| crates/kestrel-sys/src/apple/cf.rs | from_utf8_bytes | 2 | CFStringCreateWithBytes가 돌려준 NULL 또는 +1 CFString을 비널 확인 뒤 Cf 소유권으로 감싼다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | - | 1 | 시험 전용 CoreFoundation 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | from_utf16 | 1 | 호출 동안 유효한 u16 슬라이스 포인터와 길이로 시험용 CFString을 복사 생성한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | from_utf16 | 2 | CFStringCreateWithCharacters가 돌려준 NULL 또는 +1 CFString을 비널 확인 뒤 소유한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | retain_count | 1 | 시험 중 살아 있는 비널 CFString의 참조 수만 읽는다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | release | 1 | 시험에서 지역 AtomicUsize 주소를 넘긴 TrackedRelease 소유권이 떨어질 때만 호출한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | release | 2 | 시험 함수 스택에 살아 있는 정렬된 AtomicUsize를 공유 참조로만 읽고 원자 증가한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | null_never_released_and_ownership_lifecycle | 1 | NULL 입력이 비널 검사에서 거부되어 해제 함수에 도달하지 않음을 시험한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | null_never_released_and_ownership_lifecycle | 2 | NULL Get 결과가 비널 검사에서 거부됨을 시험한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | null_never_released_and_ownership_lifecycle | 3 | 스택의 살아 있는 AtomicUsize 주소를 대여 동안만 감싸고 Drop 해제가 없음을 시험한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | null_never_released_and_ownership_lifecycle | 4 | 스택의 살아 있는 AtomicUsize 주소를 TrackedRelease 소유권으로 감싸 Drop 시 1회 해제를 시험한다. |
| crates/kestrel-sys/src/apple/cf/tests.rs | null_never_released_and_ownership_lifecycle | 5 | 살아 있는 CfString의 비널 포인터를 소유자가 살아 있는 동안만 빌린다. |
| crates/kestrel-sys/src/apple/draw.rs | - | 1 | CoreGraphics의 색 공간·비트맵 문맥·색·경로·그리기 함수와 sRGB 심볼 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 1 | 호출자가 유효한 비널 +1 CGColorSpace 소유권을 반납할 때만 호출한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 2 | 호출자로부터 넘겨받은 유효한 비널 CGColorSpace의 +1을 한 번 반납한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 3 | 호출자가 유효한 비널 +1 CGContext 소유권을 반납할 때만 호출한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 4 | 호출자로부터 넘겨받은 유효한 비널 CGContext의 +1을 한 번 반납한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 5 | 호출자가 유효한 비널 +1 CGColor 소유권을 반납할 때만 호출한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 6 | 호출자로부터 넘겨받은 유효한 비널 CGColor의 +1을 한 번 반납한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 7 | 호출자가 유효한 비널 +1 CGPath 소유권을 반납할 때만 호출한다. |
| crates/kestrel-sys/src/apple/draw.rs | release | 8 | 호출자로부터 넘겨받은 유효한 비널 CGPath의 +1을 한 번 반납한다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 1 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kCGColorSpaceSRGB의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 2 | 비널 확인한 kCGColorSpaceSRGB 이름으로 sRGB CGColorSpace를 생성한다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 3 | CGColorSpaceCreateWithName의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 4 | 할당 전 범위·넘침을 확인한 픽셀 크기와 NULL 버퍼·행 길이 0·유효한 sRGB 색 공간·0x2002 형식으로 비트맵 문맥을 만든다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 5 | CGBitmapContextCreate의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 6 | 방금 생성해 단독 소유한 유효한 CGBitmapContext의 버퍼 주소를 조회한다. |
| crates/kestrel-sys/src/apple/draw.rs | allocate | 7 | 방금 생성해 단독 소유한 유효한 CGBitmapContext의 실제 행 바이트 길이를 조회한다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 1 | Bitmap을 가변 대여한 단독 소유 문맥에 기준 그래픽 상태를 한 번 저장한다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 2 | 단독 대여한 유효한 문맥에 검증된 배율 1 또는 2를 적용한다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 3 | 단독 대여한 유효한 문맥에 검증된 높이만큼 y 평행 이동을 적용한다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 4 | 단독 대여한 유효한 문맥에 y축 반전을 적용한다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 5 | 단독 대여한 유효한 문맥에 안티앨리어싱 허용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 6 | 단독 대여한 유효한 문맥에 안티앨리어싱 사용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 7 | 단독 대여한 유효한 문맥에 글자 부드럽게 하기 허용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 8 | 단독 대여한 유효한 문맥에 글자 부드럽게 하기 사용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 9 | 단독 대여한 유효한 문맥에 서브픽셀 위치 허용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 10 | 단독 대여한 유효한 문맥에 서브픽셀 위치 사용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 11 | 단독 대여한 유효한 문맥에 서브픽셀 양자화 허용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | canvas | 12 | 단독 대여한 유효한 문맥에 서브픽셀 양자화 사용을 켠다. |
| crates/kestrel-sys/src/apple/draw.rs | pixels | 1 | 시험에서 Canvas 대여가 끝난 유효한 비트맵 문맥의 버퍼 주소를 읽는다. |
| crates/kestrel-sys/src/apple/draw.rs | pixels | 2 | 시험에서 Canvas 대여가 끝난 유효한 비트맵 문맥의 행 바이트 길이를 읽는다. |
| crates/kestrel-sys/src/apple/draw.rs | pixels | 3 | 비널과 넘침·isize 상한을 확인한 비트맵 버퍼를 Bitmap 공유 대여 동안 불변 u8 슬라이스로 빌린다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 1 | 유한하고 양수 크기이며 짧은 변 절반 이하로 제한한 반지름과 NULL 변환으로 둥근 사각형 경로를 생성한다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 2 | CGPathCreateWithRoundedRect의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 3 | 단독 가변 대여한 유효한 문맥에서 이전 경로를 비우고 새 경로를 시작한다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 4 | 단독 가변 대여한 유효한 문맥에 호출 동안 살아 있는 유효한 sRGB CGColor를 채움 색으로 설정한다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 5 | 단독 가변 대여한 유효한 문맥에 호출 동안 살아 있는 유효한 CGPath를 더한다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 6 | 단독 가변 대여한 유효한 문맥의 현재 경로를 채우고 비운다. |
| crates/kestrel-sys/src/apple/draw.rs | fill | 7 | 단독 가변 대여한 유효한 문맥에 유한한 사각형을 채운다. |
| crates/kestrel-sys/src/apple/draw.rs | polygon | 1 | 살아 있는 전용 문맥에서 새 경로를 시작한다. |
| crates/kestrel-sys/src/apple/draw.rs | polygon | 2 | 문맥과 sRGB 색은 호출 동안 살아 있다. |
| crates/kestrel-sys/src/apple/draw.rs | polygon | 3 | 전용 문맥의 시작점은 유한성 검사를 통과했다. |
| crates/kestrel-sys/src/apple/draw.rs | polygon | 4 | 시작점이 있는 현재 경로에 검사한 유한 좌표만 더한다. |
| crates/kestrel-sys/src/apple/draw.rs | polygon | 5 | 문맥과 색이 살아 있는 동안 완성한 경로를 한 번 채운다. |
| crates/kestrel-sys/src/apple/draw.rs | line | 1 | 단독 가변 대여한 유효한 문맥에서 이전 경로를 비우고 새 선 경로를 시작한다. |
| crates/kestrel-sys/src/apple/draw.rs | line | 2 | 단독 가변 대여한 유효한 문맥에 호출 동안 살아 있는 유효한 sRGB CGColor를 선 색으로 설정한다. |
| crates/kestrel-sys/src/apple/draw.rs | line | 3 | 단독 가변 대여한 유효한 문맥에 유한한 양의 선 폭을 설정한다. |
| crates/kestrel-sys/src/apple/draw.rs | line | 4 | 단독 가변 대여한 유효한 문맥의 현재 경로 시작점을 유한한 좌표로 옮긴다. |
| crates/kestrel-sys/src/apple/draw.rs | line | 5 | 단독 가변 대여한 유효한 문맥의 현재 경로에 유한한 끝점까지 선분을 더한다. |
| crates/kestrel-sys/src/apple/draw.rs | line | 6 | 단독 가변 대여한 유효한 문맥의 현재 선 경로를 그리고 비운다. |
| crates/kestrel-sys/src/apple/draw.rs | push_clip | 1 | 단독 가변 대여한 유효한 문맥에 클립 적용 전 그래픽 상태를 저장한다. |
| crates/kestrel-sys/src/apple/draw.rs | push_clip | 2 | 단독 가변 대여한 유효한 문맥의 현재 경로를 비운다. |
| crates/kestrel-sys/src/apple/draw.rs | push_clip | 3 | 단독 가변 대여한 유효한 문맥에 유한하고 음수가 아닌 크기의 클립 사각형을 적용한다. |
| crates/kestrel-sys/src/apple/draw.rs | pop_clip | 1 | clip_depth가 1 이상일 때만 단독 가변 대여한 문맥의 저장된 클립 상태를 하나 복원한다. |
| crates/kestrel-sys/src/apple/draw.rs | drop | 1 | Canvas가 저장한 남은 클립 상태와 기준 상태를 생성 시 저장한 횟수만큼만 정확히 복원한다. |
| crates/kestrel-sys/src/apple/draw.rs | srgb_color | 1 | u8 채널을 0.0~1.0으로 정규화한 네 유한 값으로 sRGB CGColor를 생성한다. |
| crates/kestrel-sys/src/apple/draw.rs | srgb_color | 2 | CGColorCreateSRGB의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/code.rs | - | 1 | CoreFoundation의 CFData·CFDictionary·CFNumber·형 번호 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/code.rs | - | 2 | Security의 SecCode 함수와 전역 키 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/code.rs | copied | 1 | 성공(0)을 확인한 Copy 함수가 지역 포인터에 쓴 +1 결과만 비널 확인 뒤 Cf로 한 번 소유한다. |
| crates/kestrel-sys/src/apple/code.rs | found | 1 | 대여 중인 서명 정보 사전에서 프레임워크 전역 키의 값 포인터만 조회한다. |
| crates/kestrel-sys/src/apple/code.rs | found | 2 | Get 결과인 NULL 또는 사전이 보유한 포인터를 사전의 대여 수명으로 묶는다. |
| crates/kestrel-sys/src/apple/code.rs | found | 3 | 살아 있는 비널 CF 객체의 형 번호만 읽는다. |
| crates/kestrel-sys/src/apple/code.rs | read | 1 | 대여 중인 비널 SecCode와 기본 플래그, NULL 요구 조건으로 유효성만 묻는다. |
| crates/kestrel-sys/src/apple/code.rs | read | 2 | 대여 중인 비널 SecCode와 지역 포인터 하나의 독점 주소를 호출 동안 넘긴다. |
| crates/kestrel-sys/src/apple/code.rs | read | 3 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kSecCodeInfoUnique의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/code.rs | read | 4 | 형 번호를 확인한 살아 있는 CFData의 길이만 읽는다. |
| crates/kestrel-sys/src/apple/code.rs | read | 5 | 길이가 정확히 20임을 확인한 CFData에서 같은 크기의 지역 배열로 복사한다. |
| crates/kestrel-sys/src/apple/code.rs | read | 6 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kSecCodeInfoStatus의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/code.rs | read | 7 | 형 번호를 확인한 살아 있는 CFNumber를 SInt64 형으로 정렬된 지역 i64 하나에 쓴다. |
| crates/kestrel-sys/src/apple/code.rs | own_code | 1 | 기본 플래그와 지역 포인터 하나의 독점 주소를 호출 동안 넘긴다. |
| crates/kestrel-sys/src/apple/code.rs | code_of | 1 | 호출 동안 살아 있는 32바이트 벡터의 주소와 길이로 새 CFData를 복사 생성한다. |
| crates/kestrel-sys/src/apple/code.rs | code_of | 2 | CFDataCreate의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/code.rs | code_of | 3 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kSecGuestAttributeAudit의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/code.rs | code_of | 4 | 연결된 프레임워크의 비널 전역 키와 살아 있는 CFData 하나만 사전에 넘긴다. |
| crates/kestrel-sys/src/apple/code.rs | code_of | 5 | NULL 호스트와 살아 있는 속성 사전, 지역 포인터 하나의 독점 주소를 호출 동안 넘긴다. |
| crates/kestrel-sys/src/apple/png.rs | - | 1 | CoreFoundation의 가변 CFData 생성·조회 함수 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/png.rs | - | 2 | CoreGraphics의 CGBitmapContextCreateImage·CGImageRelease 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/png.rs | - | 3 | ImageIO의 CGImageDestination 생성·추가·확정 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/png.rs | release | 1 | 호출자가 유효한 비널 +1 CGImage 소유권을 반납할 때만 호출한다. |
| crates/kestrel-sys/src/apple/png.rs | release | 2 | 호출자로부터 넘겨받은 유효한 비널 CGImage의 +1을 한 번 반납한다. |
| crates/kestrel-sys/src/apple/png.rs | create_data | 1 | 기본 할당자 NULL과 용량 0으로 단독 소유할 가변 CFData를 생성한다. |
| crates/kestrel-sys/src/apple/png.rs | create_data | 2 | CFDataCreateMutable의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/png.rs | create_image | 1 | 불변 대여 중인 Bitmap의 유효한 CGBitmapContext에서 이미지 스냅숏을 생성한다. |
| crates/kestrel-sys/src/apple/png.rs | create_image | 2 | CGBitmapContextCreateImage의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/png.rs | create_destination | 1 | 살아 있는 가변 CFData와 public.png CFString, 이미지 수 1, 옵션 NULL로 이미지 목적지를 생성한다. |
| crates/kestrel-sys/src/apple/png.rs | create_destination | 2 | CGImageDestinationCreateWithData의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/png.rs | add_image | 1 | 살아 있는 이미지 목적지에 스냅숏 CGImage 한 장을 추가 속성 NULL로 등록한다. |
| crates/kestrel-sys/src/apple/png.rs | finalize | 1 | 살아 있는 이미지 목적지를 확정해 인코딩 결과를 가변 CFData에 기록한다. |
| crates/kestrel-sys/src/apple/png.rs | data_length | 1 | 확정이 끝난 단독 소유 CFData의 바이트 길이를 조회한다. |
| crates/kestrel-sys/src/apple/png.rs | data_ptr | 1 | 양의 길이를 확인한 단독 소유 CFData의 읽기 전용 바이트 주소를 조회한다. |
| crates/kestrel-sys/src/apple/png.rs | copy_bytes | 1 | 같은 확정 CFData의 data_ptr·data_length에서 검증한 비널 포인터와 양의 길이로만 호출해야 한다. |
| crates/kestrel-sys/src/apple/png.rs | copy_bytes | 2 | 호출자가 같은 확정 CFData에서 검증한 비널 포인터와 양의 CFIndex 길이만 넘긴다. |
| crates/kestrel-sys/src/apple/png.rs | copy_bytes | 3 | 검증된 비널 포인터와 양의 길이로 확정 CFData 수명 안에서 불변 u8 슬라이스를 복사한다. |
| crates/kestrel-sys/src/apple/png.rs | encode_png_with | 1 | 직전에 같은 확정 data의 data_length·data_ptr로 검증한 양의 길이와 비널 포인터만 data 수명 안에서 전달한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | - | 1 | 시험 전용 CoreFoundation의 CFData 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | - | 2 | 시험 전용 CoreGraphics의 CGImage 크기 조회·그리기 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | - | 3 | 시험 전용 ImageIO의 CGImageSource 허용 형식·생성·조회·디코딩 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 1 | 기본 할당자 NULL과 호출 동안 유효한 바이트 슬라이스 포인터·길이로 불변 CFData를 복사 생성한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 2 | CFDataCreate의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 3 | 살아 있는 CFData와 옵션 NULL로 시험용 CGImageSource를 생성한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 4 | CGImageSourceCreateWithData의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 5 | 살아 있는 CGImageSource의 컨테이너 UTI CFString 빌림 참조를 조회한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 6 | CGImageSourceGetType의 NULL 또는 src 수명 동안 유효한 빌림 참조를 비널 확인 뒤 CfRef로 감싼다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 7 | 살아 있는 CGImageSource에 담긴 이미지 개수를 조회한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 8 | 개수가 1 이상인 살아 있는 CGImageSource에서 0번 CGImage를 옵션 NULL로 생성한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 9 | CGImageSourceCreateImageAtIndex의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 10 | 살아 있는 CGImage의 가로 화소 수를 조회한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 11 | 살아 있는 CGImage의 세로 화소 수를 조회한다. |
| crates/kestrel-sys/src/apple/png/tests.rs | decode_png_bytes | 12 | 단독 소유한 미반전 시험 Bitmap 문맥에 일치하는 크기의 살아 있는 CGImage를 그린다. |
| crates/kestrel-sys/src/apple/png/tests.rs | copy_bytes | 1 | 시험용 FakePng의 copy_bytes 구현은 안전한 슬라이스 복사만 수행하며 포인터 일치만 확인한다. |
| crates/kestrel-sys/src/apple/text.rs | - | 1 | CoreFoundation의 불리언·속성 문자열 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/text.rs | - | 2 | CoreText의 글꼴·조판·줄 함수와 속성 키 심볼 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/text.rs | metrics | 1 | 살아 있는 소유 CTFont의 비널 포인터로 상승 지표를 읽기만 한다. |
| crates/kestrel-sys/src/apple/text.rs | metrics | 2 | 살아 있는 소유 CTFont의 비널 포인터로 하강 지표를 읽기만 한다. |
| crates/kestrel-sys/src/apple/text.rs | metrics | 3 | 살아 있는 소유 CTFont의 비널 포인터로 행간 지표를 읽기만 한다. |
| crates/kestrel-sys/src/apple/text.rs | metrics | 4 | 살아 있는 소유 CTLine과 서로 겹치지 않는 지역 CGFloat 세 개를 호출 동안 단독 대여해 지표를 읽는다. |
| crates/kestrel-sys/src/apple/text.rs | offset | 1 | 살아 있는 소유 CTLine과 범위·대리 쌍 경계를 확인한 UTF-16 인덱스로 주 오프셋만 읽고 보조 출력은 NULL로 둔다. |
| crates/kestrel-sys/src/apple/text.rs | index | 1 | 살아 있는 소유 CTLine에 유한한 x 좌표로 만든 Point 값을 넘겨 UTF-16 인덱스만 조회한다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 1 | Canvas가 단독 가변 대여한 유효한 문맥에 글 그리기 전 그래픽 상태를 한 번 저장한다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 2 | 단독 가변 대여한 유효한 문맥에서 이전 경로를 비우고 새 경로 상태로 맞춘다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 3 | 단독 가변 대여한 유효한 문맥에 유한하고 음수가 아닌 크기의 글 영역을 클립으로 적용하고 같은 호출에서 상태와 함께 되돌린다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 4 | 단독 가변 대여한 유효한 문맥에 호출 동안 살아 있는 유효한 sRGB CGColor를 채움 색으로 설정한다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 5 | 단독 가변 대여한 유효한 문맥에 유한한 기준선 좌표로 만든 (1,0,0,-1,x,y) 글 행렬을 설정한다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 6 | 살아 있는 소유 CTLine과 단독 가변 대여한 유효한 문맥으로 줄을 그린다. |
| crates/kestrel-sys/src/apple/draw.rs | text | 7 | 같은 호출에서 저장한 그래픽 상태를 예외나 조기 반환 없이 정확히 한 번 복원한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 1 | 검증된 UI 글꼴 종류와 1~256pt 유한 크기 및 NULL 언어로 새 CTFont를 생성한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 2 | CTFontCreateUIFontForLanguage의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 3 | 방금 만든 살아 있는 CTFont에 정적 기울임 CGAffineTransform 주소와 NULL 속성을 넘겨 기울인 CTFont 복사본을 생성한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 4 | CTFontCreateCopyWithAttributes의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/text.rs | create_attributes | 1 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kCTFontAttributeName의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text.rs | create_attributes | 2 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kCTForegroundColorFromContextAttributeName의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text.rs | create_attributes | 3 | 프레임워크가 제공하는 불변 전역 CFBooleanRef 심볼 kCFBooleanTrue의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text.rs | create_attributes | 4 | 비널을 확인한 프레임워크 키 둘과 살아 있는 CTFont·kCFBooleanTrue 값만 사전에 넘긴다. 사전이 값을 따로 보유한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 5 | 호출 동안 살아 있는 비널 CFString과 비널 CFDictionary로 불변 CFAttributedString을 생성한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 6 | CFAttributedStringCreate의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/text.rs | create_typesetter_options | 1 | 프레임워크가 제공하는 불변 전역 CFStringRef 심볼 kCTTypesetterOptionAllowUnboundedLayout의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text.rs | create_typesetter_options | 2 | 프레임워크가 제공하는 불변 전역 CFBooleanRef 심볼 kCFBooleanFalse의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text.rs | create_typesetter_options | 3 | 비널을 확인한 프레임워크 키 하나와 kCFBooleanFalse 값만 사전에 넘긴다. |
| crates/kestrel-sys/src/apple/text.rs | new | 7 | 호출 동안 살아 있는 비널 CFAttributedString과 무제한 배치 비활성 옵션 사전으로 CTTypesetter를 생성한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 8 | CTTypesetterCreateWithAttributedStringAndOptions의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 9 | 호출 동안 살아 있는 비널 CTTypesetter와 문자열 전체 UTF-16 범위(0..len)로 CTLine을 생성한다. |
| crates/kestrel-sys/src/apple/text.rs | new | 10 | CTTypesetterCreateLine의 NULL 또는 +1 결과를 비널 확인 뒤 Cf로 소유한다. |
| crates/kestrel-sys/src/apple/text/tests.rs | - | 1 | 시험 전용 CoreFoundation CFDictionaryGetValue 선언은 arm64 macOS SDK C 원형과 C 탐침으로 대조한다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 1 | 프레임워크 전역 심볼 kCTTypesetterOptionAllowUnboundedLayout의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 2 | 프레임워크 전역 심볼 kCFBooleanFalse의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 3 | 프레임워크 전역 심볼 kCFBooleanTrue의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 4 | 시험 중 살아 있는 옵션 사전에서 비널 키의 포인터 값만 조회하고 해제하지 않는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 5 | 프레임워크 전역 심볼 kCTFontAttributeName의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 6 | 프레임워크 전역 심볼 kCTForegroundColorFromContextAttributeName의 포인터 값만 읽는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 7 | 시험 중 살아 있는 속성 사전에서 글꼴 키의 포인터 값만 조회하고 해제하지 않는다. |
| crates/kestrel-sys/src/apple/text/tests.rs | typesetter_options_disable_unbounded_layout_and_attributes_match_spec | 8 | 시험 중 살아 있는 속성 사전에서 문맥 전경색 키의 포인터 값만 조회하고 해제하지 않는다. |
| crates/kestrel-sys/src/apple/class.rs | state | 1 | T를 부착한 클래스의 살아 있는 수신자만 메인에서 받는다. |
| crates/kestrel-sys/src/apple/class.rs | state | 2 | 해당 클래스의 정렬된 슬롯에서 초기 nil 또는 Box 포인터를 읽는다. |
| crates/kestrel-sys/src/apple/class.rs | state | 3 | 슬롯이 비었으면 건너뛰고 메인에서 Rc를 복제한 뒤 대여를 끝낸다. |
| crates/kestrel-sys/src/apple/draw.rs | with_context | 1 | 호출 동안 유효한 CGContext와 유한한 뷰 경계를 받고 캔버스를 밖으로 내보내지 않는다. |
| crates/kestrel-sys/src/apple/draw.rs | with_context | 2 | 기준 상태를 한 번 저장하고 Canvas 소멸자가 복원한다. |
| crates/kestrel-sys/src/apple/draw.rs | with_context | 3 | 저장한 상태에서만 뷰 경계로 클립하며 사용자 클립 깊이를 소비하지 않는다. |
| crates/kestrel-sys/src/apple/app.rs | - | 1 | AppKit의 두 NSString 전역은 SDK에서 비널 객체 포인터다. |
| crates/kestrel-sys/src/apple/app.rs | get | 1 | arm64 무인자 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | get | 2 | objc_msgSend를 SDK와 대조한 무인자 객체 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | get | 3 | 풀 안에서 조회한다. alloc의 +1은 init에 이전하고 new의 +1은 return_object가 호출자 풀에 넘긴다. NSOpenPanel의 openPanel·URL, NSURL의 path, 창의 stringWithSavedFrame도 풀 안에서만 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | set | 1 | arm64 객체 한 개와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | set | 2 | objc_msgSend를 SDK와 대조한 객체 한 개와 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | set | 3 | nil은 대리자 해제, 시스템 외관 복원이나 선택적 sender에만 쓴다. 메뉴 연결, NSOpenPanel의 setPrompt:, 창의 setFrameFromString:에는 비널 객체를 넘긴다. |
| crates/kestrel-sys/src/apple/app.rs | flag | 1 | arm64 BOOL 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | flag | 2 | objc_msgSend를 SDK와 대조한 BOOL 인자와 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | flag | 3 | 창과 뷰의 불 속성, 풀 안의 비널 NSOpenPanel의 선택 옵션에만 bool을 넘긴다. |
| crates/kestrel-sys/src/apple/app.rs | action | 1 | arm64 무인자 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | action | 2 | objc_msgSend를 SDK와 대조한 무인자 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | action | 3 | 소유한 앱의 run, 소유한 창의 center, 비널 입력 문맥의 조합 폐기·좌표 무효화에만 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | dictionary | 1 | arm64 객체 두 개와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | dictionary | 2 | objc_msgSend를 SDK와 대조한 객체 두 개와 객체 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | dictionary | 3 | 풀 안의 NSNumber와 살아 있는 CF 문자열 키를 사전에 전달한다. |
| crates/kestrel-sys/src/apple/app.rs | query | 1 | arm64 객체 인자와 BOOL 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | query | 2 | objc_msgSend를 SDK와 대조한 객체 인자와 BOOL 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | query | 3 | 비널 응답자·외관 이름·클래스로 질의한다. |
| crates/kestrel-sys/src/apple/app.rs | object_arg | 1 | arm64 객체 인자와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | object_arg | 2 | objc_msgSend를 SDK와 대조한 객체 인자와 객체 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | object_arg | 3 | 배열·외관·속성 문자열·메뉴 제목·클립보드 형식·시험 NSURL 생성에 비널 객체를 넘긴다. 속성 문자열 init의 +1은 return_object가 호출자 풀에, 메뉴 init의 +1은 Owned가 받고 나머지는 풀 안에서만 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | bounds | 1 | arm64 무인자 CGRect 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | bounds | 2 | objc_msgSend를 SDK와 대조한 무인자 CGRect 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | bounds | 3 | 비널 NSView에서 arm64 구조체 반환을 받는다. |
| crates/kestrel-sys/src/apple/app.rs | scalar | 1 | arm64 무인자 double 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | scalar | 2 | objc_msgSend를 SDK와 대조한 무인자 double 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | scalar | 3 | 연결된 비널 창의 배율과 스크롤 사건의 두 축 이동량을 값으로 읽는다. |
| crates/kestrel-sys/src/apple/app.rs | minimum | 1 | arm64 CGSize 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | minimum | 2 | objc_msgSend를 SDK와 대조한 CGSize 인자와 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | minimum | 3 | 검증된 양의 크기를 창에 값으로 전달한다. |
| crates/kestrel-sys/src/apple/app.rs | policy | 1 | arm64 NSInteger 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | policy | 2 | objc_msgSend를 SDK와 대조한 NSInteger 인자와 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | policy | 3 | 뷰의 다시 그리기 정책 값 1을 전달한다. |
| crates/kestrel-sys/src/apple/app.rs | invalidate | 1 | arm64 CGRect 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | invalidate | 2 | objc_msgSend를 SDK와 대조한 CGRect 인자와 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | invalidate | 3 | 메인에서 살아 있는 창의 비널 뷰에 뷰 경계와의 교집합인 유한한 사각형만 값으로 넘긴다. |
| crates/kestrel-sys/src/apple/app.rs | number | 1 | arm64 BOOL 인자와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | number | 2 | objc_msgSend를 SDK와 대조한 BOOL 인자와 객체 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | number | 3 | NSNumber 클래스에 참을 넘기고 풀 안에서만 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | initialize | 1 | arm64 CGRect와 두 NSUInteger 및 BOOL 인자와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app.rs | initialize | 2 | objc_msgSend를 SDK와 대조한 CGRect와 두 NSUInteger 및 BOOL 인자와 객체 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app.rs | initialize | 3 | alloc 소유권을 소비하고 반환한 창만 소유한다. |
| crates/kestrel-sys/src/apple/app.rs | launched | 1 | 메인에서 대리자 수신자의 Rc만 복제하며 초기화 전과 해제 중 nil은 건너뛴다. |
| crates/kestrel-sys/src/apple/app.rs | terminating | 1 | 메인에서 대리자 수신자의 Rc만 복제하며 초기화 전과 해제 중 nil은 건너뛴다. |
| crates/kestrel-sys/src/apple/app.rs | quit | 1 | 메인에서 대리자 수신자의 Rc만 복제하며 초기화 전과 해제 중 nil은 건너뛴다. |
| crates/kestrel-sys/src/apple/app.rs | resize | 1 | 지역 Super 포인터와 선택자를 받는 CGSize 인자 void ABI다. |
| crates/kestrel-sys/src/apple/app.rs | resize | 2 | objc_msgSendSuper를 CGSize 인자 C-unwind 형으로 바꾼다. |
| crates/kestrel-sys/src/apple/app.rs | resize | 3 | 살아 있는 뷰의 직접 부모 NSView에 받은 선택자를 그대로 넘긴다. |
| crates/kestrel-sys/src/apple/app.rs | properties | 1 | 지역 Super 포인터와 선택자를 받는 무인자 void ABI다. |
| crates/kestrel-sys/src/apple/app.rs | properties | 2 | objc_msgSendSuper를 무인자 C-unwind 형으로 바꾼다. |
| crates/kestrel-sys/src/apple/app.rs | properties | 3 | 살아 있는 뷰의 직접 부모 NSView에 받은 선택자를 그대로 넘긴다. |
| crates/kestrel-sys/src/apple/app.rs | dark | 1 | Aqua의 영속 NSString 포인터를 읽는다. |
| crates/kestrel-sys/src/apple/app.rs | dark | 2 | DarkAqua의 영속 NSString 포인터를 읽는다. |
| crates/kestrel-sys/src/apple/app.rs | changed | 1 | 메인에서 뷰 수신자의 Rc를 복제한 뒤에만 새 메시지를 보낸다. |
| crates/kestrel-sys/src/apple/app.rs | draw | 1 | 메인에서 등록한 뷰의 Rc를 복제해 재진입 중에도 소유한다. |
| crates/kestrel-sys/src/apple/app.rs | draw | 2 | drawRect 동안만 비널 현재 문맥을 빌려 저장·복원하고 해제하지 않는다. |
| crates/kestrel-sys/src/apple/app/tests.rs | - | 1 | 두 CGContext 조회는 SDK의 구조체 값 반환 원형과 같다. |
| crates/kestrel-sys/src/apple/app/tests.rs | graphics | 1 | 시험 비트맵이 소유한 문맥의 변환을 값으로 읽는다. |
| crates/kestrel-sys/src/apple/app/tests.rs | graphics | 2 | 같은 문맥의 클립을 값으로 읽는다. |
| crates/kestrel-sys/src/apple/app/tests.rs | two_draws_restore_context_and_protect_outside_pixels | 1 | 비트맵 소유 중 유효한 문맥을 빌리고 콜백이 끝난 뒤 화소를 읽는다. |
| crates/kestrel-sys/tests/app.rs | - | 1 | 메시지 주소는 고정 형으로 바꾼 뒤에만 호출하는 인자 없는 C-unwind 형으로 받는다. |
| crates/kestrel-sys/tests/app.rs | - | 2 | 시험 프로세스의 Objective-C 런타임 심볼 넷을 SDK 원형대로 선언한다. |
| crates/kestrel-sys/tests/app.rs | sel | 1 | NUL로 끝난 선택자 이름만 넘긴다. |
| crates/kestrel-sys/tests/app.rs | get | 1 | 시험 메시지는 무인자 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/app.rs | get | 2 | 메시지 주소를 무인자 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | get | 3 | 풀 안에서 조회한 객체만 쓴다. |
| crates/kestrel-sys/tests/app.rs | action | 1 | 시험 메시지는 무인자 void 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/app.rs | action | 2 | 메시지 주소를 무인자 void 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | action | 3 | 유효한 레이어에 displayIfNeeded, 뷰에 display 또는 창에 close를 보낸다. |
| crates/kestrel-sys/tests/app.rs | schedule | 1 | 시험 메시지는 SEL·객체·double 인자와 void 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/app.rs | schedule | 2 | 메시지 주소를 SEL·객체·double 인자와 void 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | schedule | 3 | 앱에 지연 호출을 예약하고 합성 예외는 실행 고리에서 일으킨다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 1 | stop은 객체 하나와 void 반환이다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 2 | stop에 맞는 C-unwind 주소로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 3 | 공유 앱에 nil sender를 넘긴다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 4 | 합성 사건 생성은 SDK의 좌표와 정수 폭을 따른다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 5 | 생성 선택자에 맞는 고정 인자 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 6 | 고정 NSEvent 클래스 이름을 쓴다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 7 | 응용 프로그램 사건에 합성 값과 nil 문맥만 쓴다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 8 | 게시 함수는 객체와 BOOL을 받는다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 9 | 게시 선택자에 맞는 C-unwind 주소로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | wake_and_stop | 10 | 풀 안에서 생성한 사건을 공유 앱에 게시한다. |
| crates/kestrel-sys/tests/app.rs | launched | 1 | 등록된 앱 클래스를 고정 이름으로 조회한다. |
| crates/kestrel-sys/tests/app.rs | launched | 2 | 인스턴스 생성 뒤 등록된 뷰 클래스를 조회한다. |
| crates/kestrel-sys/tests/app.rs | launched | 3 | 살아 있는 콘텐츠 뷰의 런타임 클래스를 비교한다. |
| crates/kestrel-sys/tests/app.rs | child | 1 | 메인 큐에서 공유 앱 클래스를 조회한다. |
| crates/kestrel-sys/tests/app.rs | child | 2 | 대리자 메시지는 객체 하나와 void 반환이다. |
| crates/kestrel-sys/tests/app.rs | child | 3 | SDK의 시작 통지 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | child | 4 | 실행 중인 앱의 대리자에 합성 시작 통지를 한 번 전달한다. |
| crates/kestrel-sys/tests/app.rs | flag | 1 | 무인자 조회의 SDK 반환 형은 bool에 대응한다. |
| crates/kestrel-sys/tests/app.rs | flag | 2 | 메시지 주소를 bool 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | flag | 3 | 메인에서 살아 있는 창·뷰·레이어의 해당 속성만 읽는다. |
| crates/kestrel-sys/tests/app.rs | style | 1 | 무인자 조회의 SDK 반환 형은 usize에 대응한다. |
| crates/kestrel-sys/tests/app.rs | style | 2 | 메시지 주소를 usize 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | style | 3 | 메인에서 살아 있는 창·뷰·레이어의 해당 속성만 읽는다. |
| crates/kestrel-sys/tests/app.rs | minimum | 1 | 무인자 조회의 SDK 반환 형은 Size에 대응한다. |
| crates/kestrel-sys/tests/app.rs | minimum | 2 | 메시지 주소를 Size 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | minimum | 3 | 메인에서 살아 있는 창·뷰·레이어의 해당 속성만 읽는다. |
| crates/kestrel-sys/tests/app.rs | policy | 1 | 무인자 조회의 SDK 반환 형은 isize에 대응한다. |
| crates/kestrel-sys/tests/app.rs | policy | 2 | 메시지 주소를 isize 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/app.rs | policy | 3 | 메인에서 살아 있는 창·뷰·레이어의 해당 속성만 읽는다. |
| crates/kestrel-sys/tests/app.rs | launched | 4 | 마지막 창 질의는 앱을 받아 BOOL을 반환한다. |
| crates/kestrel-sys/tests/app.rs | launched | 5 | 질의 원형에 맞춰 주소를 변환한다. |
| crates/kestrel-sys/tests/app.rs | launched | 6 | 실행 중인 대리자에 공유 앱을 넘긴다. |
| crates/kestrel-sys/tests/app.rs | launched | 7 | 종료 통지는 객체 인자 하나와 void 반환이다. |
| crates/kestrel-sys/tests/app.rs | launched | 8 | 종료 통지 원형으로 주소를 변환한다. |
| crates/kestrel-sys/tests/app.rs | launched | 9 | 실행 중인 대리자에 합성 종료 통지를 전달한다. |
| crates/kestrel-sys/src/apple/app/control.rs | activation_policy | 1 | arm64 무인자 NSInteger 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/control.rs | activation_policy | 2 | objc_msgSend를 SDK와 대조한 activationPolicy 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/control.rs | activation_policy | 3 | 메인에서 살아 있는 공유 앱의 활성화 정책만 조회한다. |
| crates/kestrel-sys/src/apple/app/control.rs | set_activation_policy | 1 | arm64 NSInteger 인자와 BOOL 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/control.rs | set_activation_policy | 2 | objc_msgSend를 SDK와 대조한 setActivationPolicy: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/control.rs | set_activation_policy | 3 | 메인에서 살아 있는 공유 앱에 SDK와 대조한 Regular 정책 값을 전달한다. |
| crates/kestrel-sys/src/apple/app/control.rs | activate_app | 1 | arm64 무인자 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/control.rs | activate_app | 2 | objc_msgSend를 SDK와 대조한 무인자 void 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/control.rs | activate_app | 3 | 메인에서 살아 있는 공유 앱에 activate만 보낸다. |
| crates/kestrel-sys/src/apple/app/control.rs | is_key_window | 1 | arm64 무인자 BOOL 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/control.rs | is_key_window | 2 | objc_msgSend를 SDK와 대조한 무인자 BOOL 반환 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/control.rs | is_key_window | 3 | 메인에서 살아 있는 창의 isKeyWindow만 조회한다. |
| crates/kestrel-sys/src/apple/app/control.rs | application_event | 1 | arm64 응용 프로그램 사건 생성 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/control.rs | application_event | 2 | objc_msgSend를 SDK와 대조한 NSEvent 생성 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/control.rs | application_event | 3 | 풀 안에서 NSEvent 클래스에 대조한 사건 상수와 nil 문맥으로 깨우기 사건을 만든다. |
| crates/kestrel-sys/src/apple/app/control.rs | post_event | 1 | arm64 객체와 BOOL 인자 및 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/control.rs | post_event | 2 | objc_msgSend를 SDK와 대조한 postEvent:atStart: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/control.rs | post_event | 3 | 풀 안에서 비널 확인한 사건을 살아 있는 공유 앱의 큐에 게시한다. |
| crates/kestrel-sys/src/apple/app/control.rs | appearance | 1 | AppKit의 영속 NSAppearanceNameDarkAqua 포인터를 읽는다. |
| crates/kestrel-sys/src/apple/app/control.rs | appearance | 2 | AppKit의 영속 NSAppearanceNameAqua 포인터를 읽는다. |
| crates/kestrel-sys/src/apple/app/control.rs | saved_frame | 1 | stringWithSavedFrame이 돌려준 NULL 또는 NSString을 풀이 살아 있는 동안만 CFString으로 빌리고, 풀을 떠나기 전에 글로 복사한다. |
| crates/kestrel-sys/src/apple/input.rs | - | 1 | CGEventGetIntegerValueField는 비널 사건과 32비트 필드 번호를 받아 64비트 정수를 돌려주는 SDK 원형이다. |
| crates/kestrel-sys/src/apple/input.rs | - | 2 | 선택자 이름 조회와 자동 해제는 비널 포인터 하나를 받는 런타임 원형이다. |
| crates/kestrel-sys/src/apple/input.rs | unsigned | 1 | arm64 고정 원형은 `(Id, Id) -> usize`이다. |
| crates/kestrel-sys/src/apple/input.rs | unsigned | 2 | objc_msgSend를 unsigned의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | unsigned | 3 | 콜백이 받은 비널 사건과 소유한 창의 styleMask에 SDK와 대조한 NSUInteger 조회 선택자만 보낸다. |
| crates/kestrel-sys/src/apple/input.rs | integer | 1 | arm64 고정 원형은 `(Id, Id) -> isize`이다. |
| crates/kestrel-sys/src/apple/input.rs | integer | 2 | objc_msgSend를 integer의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | integer | 3 | 마우스 사건으로 가린 뒤에만 buttonNumber·clickCount를, NSMenuItem으로 확인한 항목에만 tag를, 비널 보드에만 clearContents를, 비널 NSOpenPanel에만 runModal을 보낸다. |
| crates/kestrel-sys/src/apple/input.rs | boolean | 1 | arm64 고정 원형은 `(Id, Id) -> bool`이다. |
| crates/kestrel-sys/src/apple/input.rs | boolean | 2 | objc_msgSend를 boolean의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | boolean | 3 | 키 사건의 isARepeat, 스크롤 사건의 hasPreciseScrollingDeltas, 풀 안의 비널 NSURL의 isFileURL만 보낸다. |
| crates/kestrel-sys/src/apple/input.rs | key_code | 1 | arm64 고정 원형은 `(Id, Id) -> u16`이다. |
| crates/kestrel-sys/src/apple/input.rs | key_code | 2 | objc_msgSend를 key_code의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | key_code | 3 | 키·수정 키 사건으로 가린 뒤에만 keyCode를 보낸다. |
| crates/kestrel-sys/src/apple/input.rs | location | 1 | arm64 고정 원형은 `(Id, Id) -> Point`이다. |
| crates/kestrel-sys/src/apple/input.rs | location | 2 | objc_msgSend를 location의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | location | 3 | 마우스·스크롤 사건에 locationInWindow를, 끌기 정보에 draggingLocation을 보내고 값으로 받는다. |
| crates/kestrel-sys/src/apple/input.rs | view_point | 1 | arm64 고정 원형은 `(Id, Id, Point, Raw) -> Point`이다. |
| crates/kestrel-sys/src/apple/input.rs | view_point | 2 | objc_msgSend를 view_point의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | view_point | 3 | 살아 있는 뷰에 확인한 유한 좌표와 nil(창 좌표)을 넘기고 값으로 받는다. |
| crates/kestrel-sys/src/apple/input.rs | window_point | 1 | arm64 고정 원형은 `(Id, Id, Point) -> Point`이다. |
| crates/kestrel-sys/src/apple/input.rs | window_point | 2 | objc_msgSend를 window_point의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | window_point | 3 | 소유한 창에 확인한 유한 좌표를 넘기고 값으로 받는다. |
| crates/kestrel-sys/src/apple/input.rs | window_rect | 1 | arm64 고정 원형은 `(Id, Id, Rect, Raw) -> Rect`이다. |
| crates/kestrel-sys/src/apple/input.rs | window_rect | 2 | objc_msgSend를 window_rect의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | window_rect | 3 | 소유한 뷰에 확인한 유한 사각형과 nil(창 좌표)을 넘기고 값으로 받는다. |
| crates/kestrel-sys/src/apple/input.rs | screen_rect | 1 | arm64 고정 원형은 `(Id, Id, Rect) -> Rect`이다. |
| crates/kestrel-sys/src/apple/input.rs | screen_rect | 2 | objc_msgSend를 screen_rect의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | screen_rect | 3 | 소유한 창에 확인한 유한 사각형을 넘기고 값으로 받는다. |
| crates/kestrel-sys/src/apple/input.rs | is_by_hand | 1 | 콜백이 받은 키·왼쪽 단추 사건이 빌려준 비널 CGEvent에서 출처 프로세스 필드 하나를 값으로 읽는다. |
| crates/kestrel-sys/src/apple/input.rs | plain | 1 | NSString 형을 확인하고 콜백의 풀 안에서만 CF로 빌려 길이 확인 뒤 복사한다. |
| crates/kestrel-sys/src/apple/input.rs | content | 1 | 메인에서 등록한 뷰의 상태를 읽고 호출 전 Rc를 복제한다. |
| crates/kestrel-sys/src/apple/input.rs | event | 1 | 사건을 넘기는 상위 메서드는 객체 하나와 void 반환이다. |
| crates/kestrel-sys/src/apple/input.rs | event | 2 | objc_msgSendSuper만 Super 포인터 원형으로 변환한다. |
| crates/kestrel-sys/src/apple/input.rs | event | 3 | 유지한 뷰의 NSView 상위 구현에 원래 선택자와 사건을 넘긴다. Super는 호출 동안 스택에 있다. |
| crates/kestrel-sys/src/apple/input.rs | command | 1 | 콜백의 비널 SEL에 런타임 이름을 요청한다. |
| crates/kestrel-sys/src/apple/input.rs | command | 2 | 런타임의 영속 NUL 종료 이름을 빌려 256바이트 이내만 복사한다. |
| crates/kestrel-sys/src/apple/input.rs | return_object | 1 | 지역 풀이 끝난 뒤 new 또는 init의 +1을 호출자 풀에 한 번 넘긴다. |
| crates/kestrel-sys/src/apple/input.rs | output | 1 | 호출자가 제공한 비널 actualRange에 정렬된 NSRange 하나만 쓴다. |
| crates/kestrel-sys/tests/input.rs | - | 1 | 시험용 메시지 진입점은 형 변환 전 호출하지 않는다. |
| crates/kestrel-sys/tests/input.rs | - | 2 | 런타임과 고정 인자 사건 생성·수정 함수의 arm64 선언을 사용한다. |
| crates/kestrel-sys/tests/input.rs | class | 1 | NUL 종료 클래스 이름을 조회하고 nil을 거부한다. |
| crates/kestrel-sys/tests/input.rs | selector | 1 | 호출 동안 유효한 NUL 종료 이름을 등록한다. |
| crates/kestrel-sys/tests/input.rs | get | 1 | arm64 고정 원형은 `(Raw, Raw) -> Raw`이다. |
| crates/kestrel-sys/tests/input.rs | get | 2 | objc_msgSend를 get의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | get | 3 | 풀 안의 비널 수신자에 객체 조회 선택자만 보낸다. alloc의 +1은 initWithString:에 이전한다. |
| crates/kestrel-sys/tests/input.rs | object | 1 | arm64 고정 원형은 `(Raw, Raw, Raw) -> Raw`이다. |
| crates/kestrel-sys/tests/input.rs | object | 2 | objc_msgSend를 object의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | object | 3 | 풀 안의 비널 수신자에 호출 동안 살아 있는 객체 또는 CGEvent 하나를 넘긴다. |
| crates/kestrel-sys/tests/input.rs | send_ptr | 1 | arm64 고정 원형은 `(Raw, Raw, Raw) -> ()`이다. |
| crates/kestrel-sys/tests/input.rs | send_ptr | 2 | objc_msgSend를 send_ptr의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | send_ptr | 3 | 비널 뷰에 호출 동안 살아 있는 사건 객체나 등록된 선택자 하나를 넘긴다. |
| crates/kestrel-sys/tests/input.rs | action | 1 | arm64 고정 원형은 `(Raw, Raw) -> ()`이다. |
| crates/kestrel-sys/tests/input.rs | action | 2 | objc_msgSend를 action의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | action | 3 | 비널 뷰·창·속성 문자열에 무인자 선택자만 보낸다. release는 alloc의 +1에 한 번만 보낸다. |
| crates/kestrel-sys/tests/input.rs | unsigned | 1 | arm64 고정 원형은 `(Raw, Raw) -> usize`이다. |
| crates/kestrel-sys/tests/input.rs | unsigned | 2 | objc_msgSend를 unsigned의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | unsigned | 3 | 비널 NSString의 length와 NSArray의 count만 조회한다. |
| crates/kestrel-sys/tests/input.rs | range | 1 | arm64 고정 원형은 `(Raw, Raw) -> Range16`이다. |
| crates/kestrel-sys/tests/input.rs | range | 2 | objc_msgSend를 range의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | range | 3 | 비널 뷰의 selectedRange와 markedRange만 조회한다. |
| crates/kestrel-sys/tests/input.rs | has_marked_text | 1 | arm64 고정 원형은 `(Raw, Raw) -> bool`이다. |
| crates/kestrel-sys/tests/input.rs | has_marked_text | 2 | objc_msgSend를 has_marked_text의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | has_marked_text | 3 | 비널 뷰의 hasMarkedText만 조회한다. |
| crates/kestrel-sys/tests/input.rs | insert | 1 | arm64 고정 원형은 `(Raw, Raw, Raw, Range16) -> ()`이다. |
| crates/kestrel-sys/tests/input.rs | insert | 2 | objc_msgSend를 insert의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | insert | 3 | 비널 뷰에 풀 안에서 살아 있는 입력 객체와 값으로 넘기는 범위를 보낸다. |
| crates/kestrel-sys/tests/input.rs | mark | 1 | arm64 고정 원형은 `(Raw, Raw, Raw, Range16, Range16) -> ()`이다. |
| crates/kestrel-sys/tests/input.rs | mark | 2 | objc_msgSend를 mark의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | mark | 3 | 비널 뷰에 풀 안에서 살아 있는 입력 객체와 값으로 넘기는 두 범위를 보낸다. |
| crates/kestrel-sys/tests/input.rs | index | 1 | arm64 고정 원형은 `(Raw, Raw, Point) -> usize`이다. |
| crates/kestrel-sys/tests/input.rs | index | 2 | objc_msgSend를 index의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | index | 3 | 비널 뷰에 좌표를 값으로 넘긴다. |
| crates/kestrel-sys/tests/input.rs | substring | 1 | arm64 고정 원형은 `(Raw, Raw, Range16, *mut Range16) -> Raw`이다. |
| crates/kestrel-sys/tests/input.rs | substring | 2 | objc_msgSend를 substring의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | substring | 3 | actual은 NULL이거나 호출 동안 살아 있는 정렬된 지역 Range16 하나다. |
| crates/kestrel-sys/tests/input.rs | first_rect | 1 | arm64 고정 원형은 `(Raw, Raw, Range16, *mut Range16) -> Rect`이다. |
| crates/kestrel-sys/tests/input.rs | first_rect | 2 | objc_msgSend를 first_rect의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | first_rect | 3 | actual은 NULL이거나 호출 동안 살아 있는 정렬된 지역 Range16 하나다. |
| crates/kestrel-sys/tests/input.rs | move_to | 1 | arm64 고정 원형은 `(Raw, Raw, Point) -> ()`이다. |
| crates/kestrel-sys/tests/input.rs | move_to | 2 | objc_msgSend를 move_to의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | move_to | 3 | 시험이 연 비널 창에 좌표를 값으로 넘긴다. |
| crates/kestrel-sys/tests/input.rs | location | 1 | arm64 고정 원형은 `(Raw, Raw) -> Point`이다. |
| crates/kestrel-sys/tests/input.rs | location | 2 | objc_msgSend를 location의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | location | 3 | 비널 사건에 locationInWindow를 보내고 값으로 받는다. |
| crates/kestrel-sys/tests/input.rs | string | 1 | arm64 고정 원형은 `(Raw, Raw, *const u16, usize) -> Raw`이다. |
| crates/kestrel-sys/tests/input.rs | string | 2 | objc_msgSend를 string의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | string | 3 | 호출 동안 빌린 u16 슬라이스를 그 길이만큼만 읽어 복사한다. |
| crates/kestrel-sys/tests/input.rs | key | 1 | arm64 고정 원형은 `(Raw, Raw, usize, Point, usize, f64, isize, Raw, Raw, Raw, bool, u16) -> Raw`이다. |
| crates/kestrel-sys/tests/input.rs | key | 2 | objc_msgSend를 key의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | key | 3 | 문맥은 nil, 글 두 개는 풀 안의 NSString이고 나머지는 값이다. |
| crates/kestrel-sys/tests/input.rs | mouse | 1 | arm64 고정 원형은 `(Raw, Raw, usize, Point, usize, f64, isize, Raw, isize, isize, f32) -> Raw`이다. |
| crates/kestrel-sys/tests/input.rs | mouse | 2 | objc_msgSend를 mouse의 고정 인자와 반환 형에 맞춰 변환한다. |
| crates/kestrel-sys/tests/input.rs | mouse | 3 | 문맥은 nil이고 나머지는 값이다. |
| crates/kestrel-sys/tests/input.rs | from_graphics | 1 | 소유한 비널 지역 사건의 좌표만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/input.rs | from_graphics | 2 | 소유한 비널 지역 사건의 수정 키만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/input.rs | from_graphics | 3 | NSEvent가 자기 참조를 가진 뒤 생성 소유권을 한 번 해제한다. |
| crates/kestrel-sys/tests/input.rs | observe | 1 | 시험 프로세스의 클래스에서 고정된 메서드를 찾는다. |
| crates/kestrel-sys/tests/input.rs | observe | 2 | 같은 ABI로 원자 계수만 하는 IMP를 이 프로세스에서만 설치한다. |
| crates/kestrel-sys/tests/input.rs | observe | 3 | 동기 시험이 끝나면 같은 메서드에 원래 IMP를 복원한다. |
| crates/kestrel-sys/tests/input.rs | interpreted_return | 1 | 출처 없이 고정 인자로 지역 ↩ 누름 사건을 만든다. |
| crates/kestrel-sys/tests/input.rs | interpreted_return | 2 | 소유한 비널 지역 사건의 출처 프로세스와 되풀이 값만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/input.rs | protocol_and_context | 1 | 고정한 프로토콜 이름을 조회한 뒤 nil을 거부한다. |
| crates/kestrel-sys/tests/input.rs | protocol_and_context | 2 | 등록된 클래스와 비널 프로토콜만 대조한다. |
| crates/kestrel-sys/tests/input.rs | synthetic_events | 1 | 출처 없이 고정 인자로 지역 왼쪽 단추 사건을 만든다. |
| crates/kestrel-sys/tests/input.rs | synthetic_events | 2 | 소유한 비널 지역 사건의 출처 프로세스 값만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/input.rs | synthetic_events | 3 | 출처 없이 고정 인자로 지역 마우스 사건을 만든다. |
| crates/kestrel-sys/tests/input.rs | synthetic_events | 4 | 출처 없이 고정 인자 두 축의 지역 스크롤 사건을 만든다. |
| crates/kestrel-sys/tests/input.rs | synthetic_events | 5 | 소유한 비널 지역 스크롤 사건의 두 단계 값만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/input.rs | main | 1 | 열거한 창의 비널 콘텐츠 뷰에서 실제 클래스를 읽는다. |
| crates/kestrel-sys/src/apple/app/menu.rs | set_mask | 1 | arm64 NSUInteger 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/menu.rs | set_mask | 2 | objc_msgSend를 SDK와 대조한 setKeyEquivalentModifierMask: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/menu.rs | set_mask | 3 | 비널 메뉴 항목에 검사한 수정 키 마스크만 넘긴다. |
| crates/kestrel-sys/src/apple/app/menu.rs | set_tag | 1 | arm64 NSInteger 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/menu.rs | set_tag | 2 | objc_msgSend를 SDK와 대조한 setTag: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/menu.rs | set_tag | 3 | 비널 메뉴 항목에 u16에서 넓힌 번호만 넘긴다. |
| crates/kestrel-sys/src/apple/app/menu.rs | new_item | 1 | arm64 객체·선택자·객체 인자와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/app/menu.rs | new_item | 2 | objc_msgSend를 SDK와 대조한 initWithTitle:action:keyEquivalent: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/app/menu.rs | new_item | 3 | 비널 제목·키와 고정 선택자 또는 NULL을 넘긴다. alloc의 +1을 init에 이전하고 결과의 +1은 Owned가 받는다. |
| crates/kestrel-sys/src/apple/app/menu.rs | numbered | 1 | 대리자 클래스에 등록한 콜백의 수신자에서만 대리자 상태를 읽는다. |
| crates/kestrel-sys/src/apple/ax.rs | - | 1 | 알림을 보내는 AppKit의 공개 함수 둘을 SDK 선언과 같은 형으로 선언한다. 알림이 콜백을 부를 수 있어 C-unwind다. |
| crates/kestrel-sys/src/apple/ax.rs | element | 1 | 이 클래스로 만든 객체의 상태만 읽는다. 상태는 번호와 원자값뿐이라 스레드를 가리지 않는다. |
| crates/kestrel-sys/src/apple/ax.rs | written | 1 | NSString인지 확인한 비널 값을 콜백의 풀 안에서만 CF로 빌려 길이 확인 뒤 복사한다. |
| crates/kestrel-sys/src/apple/ax.rs | above | 1 | 상위 구현의 무인자 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | above | 2 | objc_msgSendSuper만 Super 포인터 원형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | above | 3 | 살아 있는 내용 뷰의 NSView 상위 구현에 접근성 자식만 묻는다. Super는 호출 동안 스택에 있다. |
| crates/kestrel-sys/src/apple/ax.rs | frame | 1 | arm64 무인자 사각형 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | frame | 2 | objc_msgSend를 SDK와 대조한 accessibilityFrame 형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | frame | 3 | 풀 안의 비널 접근성 객체에서 값으로 받는다. |
| crates/kestrel-sys/src/apple/ax.rs | place | 1 | arm64 사각형 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | place | 2 | objc_msgSend를 SDK와 대조한 setAccessibilityFrameInParentSpace: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | place | 3 | 소유한 접근성 객체에 확인한 크기의 자리를 값으로 넘긴다. |
| crates/kestrel-sys/src/apple/ax.rs | count | 1 | arm64 NSInteger 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | count | 2 | objc_msgSend를 SDK와 대조한 정수를 받는 접근성 설정 형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | count | 3 | 소유한 접근성 객체에 고정 이름의 정수 설정만 보낸다. |
| crates/kestrel-sys/src/apple/ax.rs | number_of | 1 | arm64 NSInteger 인자와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | number_of | 2 | objc_msgSend를 SDK와 대조한 numberWithInteger: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | number_of | 3 | NSNumber 클래스에 값을 넘기고 풀 안에서만 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | choose | 1 | arm64 NSRange 인자와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | choose | 2 | objc_msgSend를 SDK와 대조한 setAccessibilitySelectedTextRange: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | choose | 3 | 글 안에 드는 것을 확인한 범위만 소유한 접근성 객체에 넘긴다. |
| crates/kestrel-sys/src/apple/ax.rs | tell | 1 | 살아 있는 뷰나 유지한 접근성 객체와 풀 안의 이름을 넘긴다. 빌려 둔 것이 없을 때 부른다. |
| crates/kestrel-sys/src/apple/ax.rs | announce | 1 | 살아 있는 창과 풀 안의 이름·사전을 넘긴다. 빌려 둔 것이 없을 때 부른다. |
| crates/kestrel-sys/src/apple/ax.rs | put | 1 | arm64 객체 두 개와 void 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/ax.rs | put | 2 | objc_msgSend를 SDK와 대조한 setObject:forKey: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/ax.rs | put | 3 | 새로 만든 사전에 비널 값과 NSString 키를 넣는다. |
| crates/kestrel-sys/src/apple/board.rs | - | 1 | 평문 형식 이름은 AppKit이 제공하는 변하지 않는 비널 전역 객체다. |
| crates/kestrel-sys/src/apple/board.rs | put | 1 | arm64 객체 두 개와 BOOL 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/board.rs | put | 2 | objc_msgSend를 SDK와 대조한 setString:forType: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/board.rs | put | 3 | 비널 보드·문자열·형식 이름을 넘긴다. 보드가 글을 복사한다. |
| crates/kestrel-sys/src/apple/board.rs | read | 1 | AppKit이 시작할 때 채운 비널 형식 이름을 읽기만 한다. |
| crates/kestrel-sys/src/apple/board.rs | read | 2 | stringForType:이 돌려준 비널 NSString을 풀 안에서 CFString으로 유지한다. |
| crates/kestrel-sys/src/apple/board.rs | write | 1 | AppKit이 시작할 때 채운 비널 형식 이름을 읽기만 한다. |
| crates/kestrel-sys/src/apple/board/tests.rs | - | 1 | 일반 보드 이름은 AppKit이 제공하는 변하지 않는 비널 전역 객체다. |
| crates/kestrel-sys/src/apple/board/tests.rs | count | 1 | 시험 클래스에 등록한 콜백의 수신자에서만 계수 상태를 읽는다. |
| crates/kestrel-sys/src/apple/board/tests.rs | both_directions_stop_past_four_mebibytes | 1 | AppKit이 시작할 때 채운 비널 형식 이름을 읽기만 한다. |
| crates/kestrel-sys/src/apple/board/tests.rs | public_functions_use_the_general_board | 1 | AppKit이 시작할 때 채운 비널 보드 이름을 읽기만 한다. |
| crates/kestrel-sys/src/apple/dragging.rs | - | 1 | 파일 주소 형식 이름과 파일만 읽는 선택의 이름은 AppKit이 제공하는 변하지 않는 비널 전역 객체다. |
| crates/kestrel-sys/src/apple/dragging.rs | objects | 1 | arm64 객체 두 개와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/dragging.rs | objects | 2 | objc_msgSend를 SDK와 대조한 readObjectsForClasses:options: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/dragging.rs | objects | 3 | 비널 보드와 풀 안의 클래스 배열·선택 사전을 넘긴다. 결과는 풀 안에서만 쓴다. |
| crates/kestrel-sys/src/apple/dragging.rs | await_files | 1 | AppKit이 시작할 때 채운 비널 형식 이름을 읽기만 한다. |
| crates/kestrel-sys/src/apple/dragging.rs | files | 1 | AppKit이 시작할 때 채운 비널 선택 이름을 읽기만 한다. |
| crates/kestrel-sys/tests/dragging.rs | - | 1 | 메시지 함수 주소를 담는 형이며 고정 인자 형으로 바꾼 뒤에만 부른다. |
| crates/kestrel-sys/tests/dragging.rs | - | 2 | Objective-C 런타임의 공개 함수를 SDK 선언과 같은 형으로 선언한다. |
| crates/kestrel-sys/tests/dragging.rs | selector | 1 | NUL로 끝나는 고정 이름으로 선택자를 등록한다. |
| crates/kestrel-sys/tests/dragging.rs | class | 1 | NUL로 끝나는 고정 이름으로 AppKit 클래스를 찾는다. |
| crates/kestrel-sys/tests/dragging.rs | get | 1 | 시험 메시지는 무인자 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/dragging.rs | get | 2 | 메시지 주소를 무인자 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/dragging.rs | get | 3 | 풀 안에서 조회한 객체만 쓴다. |
| crates/kestrel-sys/tests/dragging.rs | give | 1 | 시험 메시지는 객체 인자와 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/dragging.rs | give | 2 | 메시지 주소를 객체 인자와 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/dragging.rs | give | 3 | 풀 안의 비널 객체와 시험이 만든 인자만 넘긴다. |
| crates/kestrel-sys/tests/dragging.rs | copies | 1 | 시험 메시지는 객체 인자와 NSUInteger 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/dragging.rs | copies | 2 | 메시지 주소를 객체 인자와 NSUInteger 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/dragging.rs | copies | 3 | 살아 있는 창의 뷰에 시험용 끌기 정보를 넘긴다. |
| crates/kestrel-sys/tests/dragging.rs | agrees | 1 | 시험 메시지는 객체 인자와 BOOL 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/dragging.rs | agrees | 2 | 메시지 주소를 객체 인자와 BOOL 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/dragging.rs | agrees | 3 | 살아 있는 뷰·보드·문자열에 풀 안의 객체를 넘긴다. |
| crates/kestrel-sys/tests/dragging.rs | dragged | 1 | NSObject를 부모로 시험 전용 이름의 클래스 쌍을 한 번 만든다. |
| crates/kestrel-sys/tests/dragging.rs | dragged | 2 | 등록하기 전의 클래스에 SDK 부호화와 같은 형의 함수만 더한다. |
| crates/kestrel-sys/tests/dragging.rs | dragged | 3 | 만든 클래스 쌍을 한 번만 등록한다. |
| crates/kestrel-sys/tests/menu.rs | - | 1 | 메시지 함수 주소를 담는 형이며 고정 인자 형으로 바꾼 뒤에만 부른다. |
| crates/kestrel-sys/tests/menu.rs | - | 2 | Objective-C 런타임과 CoreGraphics·CoreFoundation의 공개 함수를 SDK 선언과 같은 형으로 선언한다. |
| crates/kestrel-sys/tests/menu.rs | selector | 1 | NUL로 끝나는 고정 이름으로 선택자를 등록한다. |
| crates/kestrel-sys/tests/menu.rs | class | 1 | NUL로 끝나는 고정 이름으로 AppKit 클래스를 찾는다. |
| crates/kestrel-sys/tests/menu.rs | get | 1 | 시험 메시지는 무인자 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/menu.rs | get | 2 | 메시지 주소를 무인자 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/menu.rs | get | 3 | 풀 안에서 조회한 객체만 쓴다. |
| crates/kestrel-sys/tests/menu.rs | number | 1 | 시험 메시지는 무인자 정수 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/menu.rs | number | 2 | 메시지 주소를 무인자 정수 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/menu.rs | number | 3 | 비널 메뉴와 항목의 개수·마스크만 읽는다. |
| crates/kestrel-sys/tests/menu.rs | at | 1 | 시험 메시지는 정수 인자와 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/menu.rs | at | 2 | 메시지 주소를 정수 인자와 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/menu.rs | at | 3 | 개수보다 작은 순번의 항목만 조회한다. |
| crates/kestrel-sys/tests/menu.rs | text | 1 | 풀 안에서 살아 있는 문자열의 비널 UTF-8 주소를 복사할 동안만 빌린다. |
| crates/kestrel-sys/tests/menu.rs | action | 1 | 직접 만든 항목의 선택자 이름을 조회한다. |
| crates/kestrel-sys/tests/menu.rs | action | 2 | 런타임이 보관하는 NUL로 끝나는 선택자 이름을 복사할 동안만 빌린다. |
| crates/kestrel-sys/tests/menu.rs | act | 1 | 시험 메시지는 선택자와 객체 두 개를 받고 BOOL을 반환하는 C-unwind 형이다. |
| crates/kestrel-sys/tests/menu.rs | act | 2 | 메시지 주소를 sendAction:to:from: 형으로 바꾼다. |
| crates/kestrel-sys/tests/menu.rs | act | 3 | 살아 있는 앱에 고정 선택자를 보내고 보낸 이는 nil이거나 앱이다. |
| crates/kestrel-sys/tests/menu.rs | press | 1 | 시험 메시지는 사건 주소 인자와 객체 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/menu.rs | press | 2 | 시험 메시지는 객체 인자와 BOOL 반환 C-unwind 형이다. |
| crates/kestrel-sys/tests/menu.rs | press | 3 | 출처 없이 고정 키 코드의 지역 키 사건을 만든다. |
| crates/kestrel-sys/tests/menu.rs | press | 4 | 소유한 비널 지역 사건의 수정 키만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/menu.rs | press | 5 | 소유한 비널 지역 사건의 출처 프로세스와 되풀이 필드만 바꾸고 시스템에 보내지 않는다. |
| crates/kestrel-sys/tests/menu.rs | press | 6 | 메시지 주소를 사건 주소 인자와 객체 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/menu.rs | press | 7 | 살아 있는 지역 사건에서 풀이 소유하는 NSEvent를 만든다. |
| crates/kestrel-sys/tests/menu.rs | press | 8 | 직접 만든 사건의 +1을 한 번 해제한다. |
| crates/kestrel-sys/tests/menu.rs | press | 9 | 메시지 주소를 객체 인자와 BOOL 반환 형으로 바꾼다. |
| crates/kestrel-sys/tests/menu.rs | press | 10 | 살아 있는 창이나 메뉴 막대에 풀 안의 키 사건을 넘긴다. |
| crates/kestrel-sys/src/apple/panel.rs | object_at | 1 | arm64 정수 인자와 객체 반환 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/panel.rs | object_at | 2 | objc_msgSend를 SDK와 대조한 objectAtIndex: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/panel.rs | object_at | 3 | 풀 안의 비널 배열에 개수보다 작은 순번만 넘긴다. |
| crates/kestrel-sys/src/apple/panel.rs | url_path | 1 | path가 돌려준 비널 NSString을 풀 안에서 CFString으로 유지한다. |
| crates/kestrel-sys/src/apple/notice.rs | - | 1 | libSystem의 전역 블록 클래스 기호는 주소만 쓰고 읽거나 쓰지 않는다. UserNotifications는 클래스를 이름으로 찾기 위해 연결한다. |
| crates/kestrel-sys/src/apple/notice.rs | - | 2 | 블록은 만든 뒤 바뀌지 않는 정적 값이고, 부르는 함수는 인자를 읽지 않으므로 어느 스레드에서 불려도 된다. |
| crates/kestrel-sys/src/apple/notice.rs | center | 1 | bundlePath가 돌려준 비널 NSString을 풀 안에서 CFString으로 유지한다. |
| crates/kestrel-sys/src/apple/notice.rs | ask | 1 | arm64 객체, NSUInteger 하나, 블록 포인터를 받고 값을 돌려주지 않는 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/notice.rs | ask | 2 | objc_msgSend를 SDK와 대조한 requestAuthorizationWithOptions:completionHandler: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/notice.rs | ask | 3 | 비널 센터와 정적 전역 블록을 넘긴다. 블록은 프로세스가 끝날 때까지 살아 있고, 서명은 BOOL과 객체를 받는 형이다. |
| crates/kestrel-sys/src/apple/notice.rs | request | 1 | arm64 객체 셋과 널일 수 있는 객체를 받아 객체를 돌려주는 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/notice.rs | request | 2 | objc_msgSend를 SDK와 대조한 requestWithIdentifier:content:trigger: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/notice.rs | request | 3 | 비널 이름과 내용을 넘기고 널 방아쇠는 바로 보내라는 뜻이다. 요청이 둘을 복사한다. |
| crates/kestrel-sys/src/apple/notice.rs | add | 1 | arm64 객체 둘과 널일 수 있는 블록 포인터를 받고 값을 돌려주지 않는 C-unwind 형을 쓴다. |
| crates/kestrel-sys/src/apple/notice.rs | add | 2 | objc_msgSend를 SDK와 대조한 addNotificationRequest:withCompletionHandler: 형으로 변환한다. |
| crates/kestrel-sys/src/apple/notice.rs | add | 3 | 비널 센터와 요청을 넘긴다. SDK는 널 처리기를 받는다. |
| crates/kestrel-sys/src/apple/notice/tests.rs | - | 1 | libSystem의 블록 함수 둘은 블록 주소 하나를 받아 주소를 돌려준다. |
| crates/kestrel-sys/src/apple/notice/tests.rs | the_system_reads_our_block_as_its_own | 1 | 정적 전역 블록의 주소를 넘긴다. 전역 블록은 복사하지 않고 그대로 돌려준다. |
| crates/kestrel-sys/src/apple/notice/tests.rs | the_system_reads_our_block_as_its_own | 2 | 정적 전역 블록의 주소를 넘기고 서명 자리의 주소를 받는다. |
| crates/kestrel-sys/src/apple/notice/tests.rs | the_system_reads_our_block_as_its_own | 3 | 서명은 널로 끝나는 정적 바이트열이다. |
| crates/kestrel-sys/src/apple/draw.rs | picture | 1 | 빌린 Canvas 문맥의 상태를 한 번 저장한다. |
| crates/kestrel-sys/src/apple/draw.rs | picture | 2 | 검사한 유한한 사각형의 왼쪽 아래로 원점을 옮긴다. |
| crates/kestrel-sys/src/apple/draw.rs | picture | 3 | 저장한 문맥에서 세로축을 한 번 뒤집는다. |
| crates/kestrel-sys/src/apple/draw.rs | picture | 4 | 살아 있는 Picture의 비널 CGImage와 유한한 사각형을 같은 문맥에 넘긴다. |
| crates/kestrel-sys/src/apple/draw.rs | picture | 5 | 이 함수에서 저장한 상태 한 개를 복원한다. |
| crates/kestrel-sys/src/apple/picture.rs | - | 1 | CoreFoundation의 배열·데이터·사전·수 선언은 arm64 SDK의 CFIndex와 Boolean 크기를 따른다. |
| crates/kestrel-sys/src/apple/picture.rs | - | 2 | ImageIO의 형식 제한·속성·축소본 선언은 CGImageSource.h의 OSStatus와 size_t를 따른다. |
| crates/kestrel-sys/src/apple/picture.rs | - | 3 | CGImage.h의 행 바이트와 가로·세로 반환형은 size_t다. |
| crates/kestrel-sys/src/apple/picture.rs | - | 4 | macOS SDK CoreGraphics/CGImage.h는 CGImageRef를 Swift Sendable로 명시한다. CGImageSource.h의 즉시 캐시 옵션으로 만든 불변 축소본의 +1만 옮긴다. 공급자는 복사한 CFData이며 문맥·소스·대여 포인터를 넘기지 않는다. Sync는 구현하지 않는다. |
| crates/kestrel-sys/src/apple/picture.rs | allow | 1 | 살아 있는 두 UTI 문자열의 주소와 정적 원소 콜백을 넘긴다. |
| crates/kestrel-sys/src/apple/picture.rs | allow | 2 | CFArrayCreate의 NULL 또는 +1 결과를 검사해 소유한다. |
| crates/kestrel-sys/src/apple/picture.rs | allow | 3 | CGImageSource.h의 프로세스당 한 번 조건을 OnceLock으로 지키며 PNG·JPEG 배열이 살아 있다. 실패도 기억한다. |
| crates/kestrel-sys/src/apple/picture.rs | property | 1 | 살아 있는 속성 사전에서 정적 키의 값을 빌린다. |
| crates/kestrel-sys/src/apple/picture.rs | property | 2 | 사전이 보유하는 비널 CF 객체의 형을 조회한다. |
| crates/kestrel-sys/src/apple/picture.rs | property | 3 | CFNumber임을 확인하고 SInt64 형 번호 4와 정렬된 i64 쓰기 주소를 넘긴다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 1 | 20 MB 이하 비어 있지 않은 슬라이스를 호출 중 복사한다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 2 | CFDataCreate의 NULL 또는 +1을 검사해 소유한다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 3 | 형식 제한 성공 뒤 불변 CFData와 기본 옵션으로 소스를 만든다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 4 | Create의 NULL 또는 +1 소스를 검사해 소유한다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 5 | 살아 있는 소스의 형식 식별자를 빌린다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 6 | NULL을 거르고 소스가 살아 있는 동안만 CFString을 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 7 | 제한된 소스의 0번 속성을 기본 옵션으로 복사한다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 8 | Copy의 NULL 또는 +1 사전을 검사해 소유한다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 9 | SDK의 정적 화소 폭 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 10 | SDK의 정적 화소 높이 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | source | 11 | SDK의 정적 방향 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 1 | SInt32 형 번호 3에 맞는 정렬된 i32 주소로 수를 복사한다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 2 | Create의 NULL 또는 +1 수를 검사해 소유한다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 3 | 정적 CFBoolean 참을 빌린다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 4 | 정적 축소본 긴 변 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 5 | 정적 축소본 생성 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 6 | 정적 방향 변환 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 7 | 정적 즉시 캐시 키를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 8 | 정적 키·참과 살아 있는 긴 변 수를 사전이 유지한다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 9 | 속성을 검사한 소스의 0번에 크기 제한과 회전을 갖춘 비널 옵션을 넘긴다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 10 | Create의 NULL 또는 +1 CGImage를 검사해 소유한다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 11 | 살아 있는 소스의 0번 완료 상태를 확인한다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 12 | 소유한 비널 CGImage의 행 바이트 수를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 13 | 같은 CGImage의 높이를 읽는다. |
| crates/kestrel-sys/src/apple/picture.rs | thumbnail | 14 | 같은 CGImage의 폭을 읽는다. |

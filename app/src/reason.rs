use kestrel_proto::Refusal;

pub(crate) fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Stranger => "다른 판의 Kestrel이 켜져 있습니다. 앱을 끝내고 다시 여세요",
        Refusal::Denied => "이 창에서는 프로젝트를 다룰 수 없습니다",
        Refusal::Missing => "프로젝트나 작업 공간, 터미널을 찾을 수 없습니다",
        Refusal::Taken(_) => "이미 있는 프로젝트입니다",
        Refusal::Unusable => "프로젝트로 쓸 수 없는 폴더입니다",
        Refusal::Full => "프로젝트나 작업 공간, 터미널이 너무 많습니다",
        Refusal::Absent => "Ghostty가 없습니다. 설치한 뒤 다시 여세요 (ghostty.org)",
        Refusal::Barred => {
            "Ghostty를 다룰 권한이 없습니다. 시스템 설정 → 개인정보 보호 및 보안 → 자동화 → Kestrel에서 켜세요"
        }
        Refusal::Disabled => "Ghostty 설정의 macos-applescript를 true로 바꾸세요",
        Refusal::Unopened => "Ghostty가 터미널을 열지 못했습니다",
        Refusal::Unsaved => "프로젝트 목록을 저장하지 못했습니다",
        Refusal::Exists => "같은 이름의 브랜치나 폴더가 이미 있습니다",
        Refusal::Unversioned => "git 저장소의 맨 위 폴더가 아닙니다",
        Refusal::Unsafe => {
            "이 저장소의 git 설정은 다른 프로그램을 실행하거나 연결을 바꿉니다. 터미널에서 워크트리를 만들면 여기에서 열 수 있습니다"
        }
        Refusal::Offline => "GitHub에 연결하지 못했습니다",
        Refusal::Unseen => "저장소나 브랜치, PR이 없거나 볼 권한이 없습니다",
        Refusal::Gitless => "git을 쓸 수 없습니다. 터미널에서 xcode-select --install을 실행하세요",
        Refusal::Failed => "git이 끝내지 못했습니다. 터미널에서 해 보면 이유가 보입니다",
        Refusal::Uninstalled => {
            "그 도구를 찾을 수 없습니다. 설치하고 터미널에서 한 번 로그인한 뒤 다시 해 보세요"
        }
        Refusal::Armed => {
            "작업 폴더의 .agents나 .gemini에 agy가 묻지 않고 실행하는 파일이 있어 시키지 않았습니다. 치우거나 claude에게 시키세요"
        }
        Refusal::Unguarded => {
            "agy가 묻지 않고 실행하게 설정되어 있어 시키지 않았습니다. agy의 /config에서 toolPermission을 request-review로 바꾸세요"
        }
        Refusal::Busy => {
            "다른 판의 Kestrel에서 에이전트가 일하고 있습니다. 끝나거나 멈춘 뒤 다시 여세요"
        }
        Refusal::Unstarted => "에이전트에게 전하지 못했습니다. 다시 보내 보세요",
        Refusal::Spent => "토큰 상한에 닿았습니다. 상한을 올린 뒤 다시 보내세요",
        Refusal::Working => "일하는 중에는 바꿀 수 없습니다. 멈춘 뒤 다시 고르세요",
        Refusal::Away => {
            "Ghostty에서 이어 열려 있습니다. 그 탭에서 끝내면 여기서 이어 갈 수 있습니다"
        }
        Refusal::Untrusted => "kestrel.json이나 그 프로그램이 바뀌었습니다. 읽고 다시 신뢰하세요",
        Refusal::Unknown | Refusal::Invalid => "데몬이 요청을 받지 않았습니다",
    }
}

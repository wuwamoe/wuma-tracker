# Wuma Tracker (명조 맵스 트래커)

Wuma Tracker는 게임 **명조: 워더링 웨이브**의 인게임 플레이어 위치를 실시간으로 공유하고 웹 맵과 연동할 수 있도록 도와주는 데스크톱 애플리케이션입니다. 이 프로그램을 사용하면 친구와 함께 탐험할 때 서로의 위치를 쉽게 확인하거나, 개인 방송 등에서 자신의 위치를 지도 위에 표시하는 등 다양하게 활용할 수 있습니다.

Tauri, SvelteKit, TypeScript를 기반으로 제작되었습니다.

-----

## 🌟 주요 기능

  * **실시간 위치 추적**: 플레이어의 좌표(x, y, z)와 방향(pitch, yaw, roll)을 실시간으로 읽습니다. Windows에서는 함께 설치되는 커널 드라이버(`WumaDisplayService`)가, macOS에서는 앱이 직접 게임 메모리를 읽습니다.
  * **WebRTC 기반 위치 공유**: WebRTC 기술을 활용하여 다른 유저와 P2P로 위치 데이터를 공유하거나, 로컬 웹소켓 서버를 통해 다른 애플리케이션으로 데이터를 전송할 수 있습니다.
  * **간편한 연결 코드**: 8자리의 Base36 코드를 생성하여 다른 사용자와 쉽게 연결을 공유할 수 있습니다.
  * **외부 서버 연동**: 중앙 서버(`wss://concourse.wuwa.moe`)와 연결하여 원격으로 위치 데이터를 공유하는 기능을 지원합니다.
  * **자동 업데이트**: 새로운 버전이 출시되면 앱 내에서 자동으로 업데이트를 확인하고 설치할 수 있습니다.
  * **직관적인 UI**: SvelteKit과 Tailwind CSS를 기반으로 한 깔끔하고 사용하기 쉬운 인터페이스를 제공합니다.

-----

## 📖 사용 방법

1.  **프로그램 실행**: Wuma Tracker를 실행합니다 (Windows에서는 관리자 권한이 필요합니다).
2.  **게임 연결**: 게임이 켜져 있으면 `게임 연결`, 꺼져 있으면 `게임 실행`을 누릅니다. `고급 설정`의 `게임 자동 연결`을 켜면 게임이 켜질 때 자동으로 연결됩니다.
3.  **위치 공유**:
      * **친구와 공유**: 오른쪽 위의 공유 아이콘(`외부 공유방 연결`)을 누르면 8자리 방 코드가 만들어집니다. 코드를 누르면 복사됩니다.
      * **같은 PC의 맵스**: 로컬 웹소켓 주소(`ws://127.0.0.1:46821`)로 바로 연결됩니다.
4.  **문제가 있을 때**: `고급 설정`의 `드라이버 진단 및 자동 해결`이 드라이버 상태를 확인하고 고칠 수 있는 것은 고칩니다. 고치지 못하면 `진단 정보 복사`로 받은 내용을 문의할 때 붙여 주세요.

-----

## 💻 개발 환경 설정

이 프로젝트를 개발하기 위한 추천 환경입니다.

  * **[VS Code](https://code.visualstudio.com/)**: 코드 에디터
  * **[Svelte for VS Code](https://marketplace.visualstudio.com/items?itemName=svelte.svelte-vscode)**: Svelte 언어 지원
  * **[Tauri](https://marketplace.visualstudio.com/items?itemName=tauri-apps.tauri-vscode)**: Tauri 프레임워크 지원
  * **[rust-analyzer](https://marketplace.visualstudio.com/items?itemName=rust-lang.rust-analyzer)**: Rust 언어 지원

-----

## 🚀 시작하기

1.  **저장소 복제**:

    ```bash
    git clone https://github.com/wuwamoe/wuma-tracker.git
    cd wuma-tracker
    ```

2.  **의존성 설치**: 이 프로젝트는 `bun`을 사용합니다.

    ```bash
    bun install
    ```

3.  **개발 실행**: Windows에서는 관리자 권한 터미널에서 실행해야 합니다.

    ```bash
    bun run tauri dev
    ```

    게임이나 관리자 권한 없이 화면만 보려면, Tauri IPC를 흉내 낸 개발 페이지를 씁니다 (`http://localhost:1420`).

    ```bash
    bun run dev:mock
    ```

4.  **검사**: CI(`check.yml`)가 매 푸시마다 돌리는 것과 같습니다.

    ```bash
    bun run format:check && bun run check && bun test unit && node scripts/check-contracts.mjs
    ```

    ```bash
    cd src-tauri && cargo test --lib && cargo fmt --check
    ```

macOS에서 게임 프로세스 메모리를 읽으려면 앱이 `com.apple.security.cs.debugger` entitlement로 서명되어야 합니다. 개발자 계정 없이 개인 테스트용 DMG를 만들려면 ad-hoc 서명으로 빌드합니다.

```bash
bun run tauri build --bundles dmg --config '{"bundle":{"createUpdaterArtifacts":false,"macOS":{"signingIdentity":"-"}}}'
```

이 방식은 Developer ID 서명과 notarization을 거치지 않으므로, 다른 Mac에서 처음 열 때 Gatekeeper 경고가 표시될 수 있습니다.

-----

## 📦 빌드와 배포

- **Windows 정식 배포**: `scripts/release-local.ps1`이 빌드, EV 코드 서명, 업데이터 서명, `latest.json` 생성까지 하고 `dist/release-<버전>/`에 배포 파일을 모읍니다. `-SkipSign`은 서명 없이 빌드만 하는 점검용입니다.
- **macOS DMG**: GitHub Actions의 `macos-attach` 워크플로우를 수동 실행해 기존 릴리스에 붙입니다.
- **CI 빌드**: `release` 브랜치에 푸시하면 `main.yml`이 서명 없이 빌드해 초안 릴리스를 만듭니다. 이미 게시된 버전이면 실패합니다.
- 드라이버를 다시 서명했으면 `driver/signed/WumaDisplayService.sys`를 반드시 함께 커밋합니다.

-----

## 📂 프로젝트 구조

```
.
├── src/                         # SvelteKit 프론트엔드
│   ├── routes/+page.svelte      # 화면 조립과 시작 시 동작
│   └── lib/
│       ├── tauri/               # 백엔드 호출(api.ts)과 타입
│       ├── state/               # 공유 상태 (.svelte.ts)
│       ├── logic/               # 순수 함수 (unit/에서 테스트)
│       └── components/app/      # 화면 컴포넌트
├── src-tauri/src/               # Rust 백엔드
│   ├── lib.rs                   # 앱 시작과 종료 순서
│   ├── commands.rs              # 프론트엔드가 호출하는 명령
│   ├── config.rs, app_state.rs, events.rs, protocol.rs, tray.rs, logging.rs
│   ├── supervisor/              # 이벤트 루프, 게임 연결(tracking)
│   ├── signaling/               # 로컬 웹소켓 서버, 외부 공유방(concourse)
│   ├── collector/               # 좌표 수집 루프, 오프셋
│   ├── platform/windows/        # 드라이버 연결, 서비스 관리, 진단(doctor)
│   └── platform/macos/          # macOS 메모리 읽기
├── driver/                      # Windows 커널 드라이버 (별도 서명)
├── installer/                   # WPF 설치 프로그램
├── scripts/                     # 배포·검사·개발 도구
└── unit/                        # 프론트엔드 단위 테스트
```

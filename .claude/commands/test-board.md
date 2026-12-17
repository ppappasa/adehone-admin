---
description: 시험판(연계 클라이언트 시뮬레이터와 임시 관리자 서버)을 시작·점검·종료하고 인수 시험을 실행한다
argument-hint: up | status | scenarios [옵션] | stop | help
allowed-tools: Bash(node tools/linked-client-sim/bin/sim.mjs:*), Bash(node --version), Bash(which sqlite3), Bash(ls:*), Bash(find server:*), Bash(lsof:*), Bash(ps:*)
disable-model-invocation: true
---

# /test-board

`tools/linked-client-sim`을 실행하는 얇은 껍데기다. **사용법과 시나리오 목록의 기준은 `tools/linked-client-sim/README.md`** 이며, 이 파일에 복사하지 않는다(어긋나기 때문이다). 새 시험 종류(스킬 승인, 사용자 관리 등)가 생기면 그 도구의 동작이나 시나리오로 추가하고, 이 명령은 같은 동작 이름으로 계속 쓴다.

요청한 동작: `$ARGUMENTS`

## 동작 고르기

첫 단어로 정한다. 비어 있거나 `help`면 **아무것도 실행하지 않고** 아래 도움말만 보여 준다.

| 동작 | 하는 일 |
|---|---|
| `up` | 시험용 관리자 서버(`127.0.0.1:18095`)와 시뮬레이터 화면(`127.0.0.1:18090`)을 백그라운드로 띄운다. 두 포트에 이전 시험판이 떠 있으면 끄고 새로 띄운다 |
| `status` | 띄워 둔 시험판이 실행 중인지 본다 |
| `scenarios` | 인수 시험을 새 임시 서버(`18096`)에서 실행하고 결과를 요약한다. 켜 둔 `up`과 겹치지 않는다 |
| `stop` | `up`으로 띄운 시험판을 종료한다 |
| `help` | 이 표와 README 위치 |

## 공통 사전 점검 (`up`, `scenarios`)

아래를 차례로 확인하고, 하나라도 빠지면 이유와 해결 방법을 알려 주고 멈춘다.

1. `node --version`이 22 이상이다.
2. `which sqlite3`가 나온다(시나리오가 토큰·잠금 만료를 흉내 낼 때 쓴다).
3. 관리자 서버 실행 파일이 있다: `SYNAPSE_LAB_CONSOLE_BIN` 환경 변수의 경로, 없으면 `target/debug/synapse-lab-console`.

**실행 파일이 없으면 자동으로 빌드하지 말고 `AskUserQuestion`으로 먼저 묻는다.** 선택지는 다음과 같다.

- **콘솔 포함 빌드(권장)**: `npm --prefix console run build` 다음에 `SYNAPSE_LAB_REQUIRE_CONSOLE=1 cargo build -p synapse-lab-api --bin synapse-lab-console`. 관리자 콘솔(`/console/`)에서 승인·반려를 할 수 있다. 처음에는 몇 분 걸릴 수 있다.
- **콘솔 없이 빌드**: `cargo build -p synapse-lab-api --bin synapse-lab-console`. 더 빠르지만 콘솔 화면이 없어 `up`으로 손으로 시험할 때 승인할 수 없다. `scenarios`는 관리자 API를 직접 쓰므로 영향이 없다.
- **빌드하지 않음**: 위 명령만 알려 주고 끝낸다.

사용자가 고른 것만 실행한다. 빌드는 앞에서 기다리며 실행하고(시간 제한을 넉넉히 둔다), 실패하면 출력의 마지막 부분을 보여 주고 멈춘다.

실행 파일은 있지만 서버 소스가 더 새로울 수 있다. `find server -newer target/debug/synapse-lab-console -type f ( -name '*.rs' -o -name '*.sql' )`에 파일이 나오면 "실행 파일이 서버 소스보다 오래되었다"고 알리고, 같은 방식으로 다시 빌드할지 묻는다. 오래된 실행 파일로 시험하면 결과가 코드와 어긋날 수 있다.

## `up`

포트는 사용자가 준 `--sim-port`, `--admin-port` 값이고, 없으면 `18090`, `18095`다. 둘 중 하나라도 `18080`(시연 서버)이면 아무것도 끄거나 띄우지 않고 멈춘다.

1. **이전 시험판 정리.** 두 포트에 떠 있는 것이 있으면 끈 다음 새로 띄운다. 묻지 않고 진행하되, 끈 것을 마지막에 알린다.
   1. `node tools/linked-client-sim/bin/sim.mjs status --sim-port <시뮬레이터 포트>`로 본다. "실행 중"이면 같은 포트로 `node tools/linked-client-sim/bin/sim.mjs stop --sim-port <시뮬레이터 포트>`를 실행한다. 시뮬레이터가 꺼지면 함께 띄운 관리자 서버도 꺼진다.
   2. 그래도(또는 "실행 기록이 없다"고 나와서) 포트가 쓰이고 있으면, 포트마다 `lsof -nP -t -iTCP:<포트> -sTCP:LISTEN`로 프로세스 번호를 찾고 `ps -o pid=,lstart=,command= -p <번호>`로 명령줄을 확인한다. 다른 작업 폴더에서 띄운 시험판도 여기에 해당한다.
   3. 명령줄이 **시험판일 때만** 그 번호로 `kill <번호>`(SIGTERM)를 보낸다. 시험판은 `node …bin/sim.mjs up …`(시뮬레이터) 또는 `…/target/debug/synapse-lab-console`·`…/target/release/synapse-lab-console`(시험용 관리자 서버)이다. 시뮬레이터를 먼저 끄고, 관리자 서버 포트가 남아 있을 때만 관리자 서버를 끈다.
   4. 그 밖의 프로세스(브라우저, 다른 개발 서버 등)는 끄지 않는다. 프로세스 번호와 명령줄을 알리고 멈춘다. 다른 포트(`--sim-port`, `--admin-port`)로 띄우거나 사용자가 직접 끄도록 안내한다.
   5. 끈 뒤 최대 10초 동안 1초 간격으로 `lsof`를 다시 실행해 두 포트가 비었는지 본다. 그때까지 비지 않으면 남은 프로세스를 알리고 멈춘다. `kill -9`는 쓰지 않는다.
2. `node tools/linked-client-sim/bin/sim.mjs up`을 **백그라운드로** 실행한다. 사용자가 위의 "요청한 동작"에서 `up` 뒤에 옵션(예: `--keep`으로 이전 데이터 이어 쓰기, `--admin-port`, `--sim-port`)을 붙였으면 그대로 붙인다.
3. 백그라운드 출력에 `시뮬레이터 화면` 줄이 나올 때까지 몇 초 기다리며 읽는다. 나오지 않으면 출력 내용에서 원인(포트 사용 중, 실행 파일 없음 등)을 찾아 알린다.
4. 출력에서 **시뮬레이터 주소, 콘솔 주소, 관리자 아이디, 임시 비밀번호**를 사용자에게 알려 준다. 이 비밀번호는 이번 임시 서버에서만 쓰는 값이다.
5. 1단계에서 이전 시험판을 껐다면 무엇을 껐는지(프로세스 번호, 띄운 폴더) 한 줄로 알린다. 이전 시험판의 데이터는 지우지 않았고, 이번 `up`은 `--keep`이 없으면 새 데이터로 시작한다.
6. 다음 할 일을 짧게 안내한다: 시뮬레이터에서 가입 → 콘솔에서 승인 → 시뮬레이터에서 로그인, 끝나면 `/test-board stop`.

## `status`

`node tools/linked-client-sim/bin/sim.mjs status`를 실행하고 결과를 한두 줄로 전한다.

## `scenarios`

`node tools/linked-client-sim/bin/sim.mjs scenarios`에, 사용자가 위의 "요청한 동작"에서 `scenarios` 뒤에 붙인 옵션(예: `--only S05,S06`, `--strict-known`)을 그대로 붙여 실행한다. 몇 분 걸릴 수 있으니 시간 제한을 넉넉히 둔다. 결과는 **통과 / 알려진 결함 / 실패 개수**로 요약하고, 실패가 있으면 시나리오 ID와 한 줄 상세를 보여 준다. 알려진 결함은 서버 결함을 고정해 둔 것이라 실패가 아니다.

## `stop`

`node tools/linked-client-sim/bin/sim.mjs stop`을 실행하고 결과를 전한다.

- **프로세스를 이름으로 종료하지 않는다**(`pkill`, `killall` 금지). 이 도구가 띄운 것만 `stop`이 끈다. 기록이 없는 이전 시험판을 포트로 찾아 끄는 것은 `up`의 1단계에서만 한다.
- "기록이 없어 끄지 않았다"는 안내가 나오면, 안내된 `lsof` 명령과 그 의미만 사용자에게 알리고 **직접 종료하지 않는다**. 사용자가 프로세스 번호를 확인해 알려 주면 그때 그 번호로만 종료한다.

## 지킬 것

- 시연 서버(`18080`)와 운영 서버에는 연결하지 않는다. 기존 서버에 연결하는 `sim` 동작은 이 명령에 넣지 않았으며, 사용자가 직접 요청하면 README의 경고를 먼저 알린다.
- 시험판의 데이터는 `tools/linked-client-sim/.sim-data/`(git 무시)에 있고 `up`은 기본으로 새로 만든다. 이전 데이터를 쓰려면 사용자가 `--keep`을 지정해야 한다.

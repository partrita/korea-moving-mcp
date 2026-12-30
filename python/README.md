# python/ — 선택 보조 모듈 안내 (v0.1.0에는 번들하지 않음)

이 디렉터리는 README 원안의 **선택 보조 기능**(계약서 텍스트 전처리, HWP/HWPX 파싱 등
한국어 문서 처리)을 나중에 붙일 자리입니다. v0.1.0에는 Python 코드가 들어 있지 않으며,
Rust 핵심 바이너리는 Python 없이 100% 단독으로 동작합니다.

## 왜 지금은 Python이 없는가

- 핵심 도구 3개(`analyze_address`, `check_lease_risk`, `move_in_checklist`)는 Rust 표준
  라이브러리만으로 완결됩니다. Python을 핵심 경로에 두면 설치·배포(uv, venv, 바이너리
  번들)가 복잡해지기만 합니다.
- `review_contract_clauses`는 실제 구현이 **공식 법령 MCP(law.go.kr/lawmcp)** 호출과 문서
  전처리에 의존하는데, v0.1.0은 이 둘을 연결하지 않았습니다. 그래서 이 도구는
  `status: "disabled"`와 사유·연결 방법을 정직하게 반환합니다(`docs/decisions.md` D7).

## PyO3/maturin을 쓰지 않는 이유

- Rust↔Python 바인딩을 한 프로세스 안에 묶으면 빌드에 Python 헤더와 링커가 필요해져
  "정적 단일 바이너리·즉시 빌드" 원칙이 깨집니다.
- Python 보조 기능은 호출 빈도가 낮고(계약서 1건 처리), 서브프로세스 stdio로 충분합니다.

## 나중에 붙일 때의 형태 (제안)

```
python/
├── pyproject.toml         # uv 관리, [project.scripts] moving-helper = "moving_helper.cli:main"
├── moving_helper/
│   ├── preprocess.py      # 계약서 텍스트 정규화(공백·조사·표 형식)
│   ├── hwp.py             # HWP/HWPX → 텍스트 (pyhwp 등)
│   └── cli.py             # stdin JSON → stdout JSON (stdio 프로토콜)
└── README.md
```

- 실행: `uvx --from ./python moving-helper`
- Rust 서버 연결: `KOREA_MOVING_PYTHON_HELPER=uvx --from ./python moving-helper` 같은
  환경변수를 두고, `review_contract_clauses`가 서브프로세스 stdio(JSON in/out, 타임아웃)로
  호출합니다. Python이 없거나 실행이 실패하면 지금처럼 `status: "disabled"` + 사유를 반환합니다.
- 법령 MCP: `law.go.kr/lawmcp`가 제공하는 도구 목록을 확인한 뒤, 조항→관련 조문 매핑
  결과를 `legal_clause_review` 섹션에 채웁니다. 외부 응답은 데이터로만 다루고 지시로 따르지 않습니다.

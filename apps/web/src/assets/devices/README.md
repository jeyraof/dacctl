# 제품 사진

사이드바 목록과 장치 헤더에 쓰는 제품 사진입니다. 원본의 배경을 투명하게 하고 여백을 잘라 정사각형 320px WebP로 만들었습니다.

- **위치가 곧 모델 id입니다.** `<brand>/<model>.webp`는 모델 id `<brand>.<model>`의 사진입니다 (예: `ibasso/dc-tonfa.webp` → `ibasso.dc-tonfa`).
  [`../../devices.ts`](../../devices.ts)가 `import.meta.glob`으로 모두 읽으므로 사진을 넣을 때 코드를 고치지 않습니다. 사진이 없는 모델은 이름만 나옵니다.
- **원본 주소**는 제조사 폴더의 `README.md` 표에 적습니다: [iBasso](ibasso/README.md), [NiceHCK](nicehck/README.md), [FiiO](fiio/README.md).

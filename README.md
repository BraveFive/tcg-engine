<!--
ゲーム用 README の雛形。/kickoff で仕様が承認されたときに、この内容で README.md を差し替える。
各節の「更新:」の注記は、いつ誰が書き換えるかを示す。差し替え後も注記は残す（表示はされない）。
記述が docs/spec.md と食い違った場合は、仕様書を正とし、README を直す。
-->
# TCG Engine（仮称）

<!-- 更新: /kickoff（spec 1 概要から 2〜3 文）。CR で概要が変わったら /after-approval -->
ルールとカードを定義して渡すと、トレーディングカードゲーム（TCG）の対戦を最初から最後まで進行できる、ゲーム組み込み用のライブラリです。
提供するのは TCG を遊ぶための機能だけで、描画・音・入力・通信は含みません。
独自の TCG を主役にしたゲームにも、別ジャンルのゲームの中のミニゲームにも使えます。

## 開発状況
<!-- 更新: /kickoff（フェーズのみ）、/plan-milestones（表を作る）、G3 と G4 の承認時に /after-approval。最新版は /release と、gate:release の承認時に /after-approval -->
- フェーズ: 5-実装ループ
- 最新版: なし（版の一覧は [docs/releases.md](docs/releases.md)）
- 最終更新: 2026-12-31

| マイルストーン | 遊べるようになること | 状態 |
|----------------|----------------------|------|
| M1 ユニットで戦う最小の対戦 | 対戦ツールで、効果のないユニットだけの見本 A を、無作為に選ぶ AI を相手に最後まで遊べる。 | 予定 |
| M2 カードの効果 | 見本 A の、打ち消し以外のカードを使って対戦できる。対象や効果を選び、誘発や続く効果が働く。 | 予定 |
| M3 応答と、見本 A の完成 | 見本 A を、応答・打ち消し・引き直しを含む完全なルールで遊べる。二人で交代しながらの対戦もできる。 | 予定 |
| M4 見本 B と、見える情報の切り分け | 性質の違う見本 B を遊べる。同じ核で、まったく違うルールが動くことを確かめる。 | 予定 |
| M5 途中保存とリプレイ | 対戦を途中で保存して続きから遊べる。終わった対戦を、リプレイで一手ずつ見返せる。 | 予定 |
| M6 定義の検査・デッキの検証・拡張 | ルールやカードの定義を自分で書き換え、誤りがあればまとめて分かる。短縮戦を遊べ、試し対戦で問題を探せる。 | 予定 |
| M7 一手先を試す AI と処理時間 | 考えて行動する AI と対戦でき、AI 同士の対戦も見られる。 | 予定 |
| M8 Web・Node.js への組み込み | ブラウザで、組み込み例の短縮戦を AI を相手に遊べる。Node.js からも同じ部品を使える。 | 予定 |
| M9 Unity への組み込み | Unity 6.7 LTS で、組み込み例の短縮戦を AI を相手に遊べる。 | 予定 |
| M10 利用者向けの文書 | 文書だけを読んで、ライブラリを組み込み、カードを追加できる。 | 予定 |

状態は `予定` / `完了` の 2 つだけを書く。実装中・確認待ちなどの細かい状態は [docs/milestones.md](docs/milestones.md) を参照する。

## 遊び方
<!-- 更新: /next-milestone（そのマイルストーンで遊べるようになった操作・ルールを、同じ PR で追記する） -->
（最初のマイルストーンの実装時に記入）

### 操作
| 操作 | キー・ボタン |
|------|--------------|

## テスト用PCの準備
<!-- 更新: /propose-stack の承認時（G1）。ツールチェーンや clone の手順が変わったら gate:stack の承認時 -->
G3 の動作確認は、対象OSのテスト用PCで自分でビルドして行います。
署名のない実行ファイルを配布すると、SmartScreen やセキュリティソフトに止められやすいためです。

対象は Windows（x64）です。

### 必要なツール
PowerShell で次を順に実行します。終わったら、PowerShell を開き直してください。

```powershell
winget install --id Git.Git -e
```

```powershell
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

```powershell
winget install --id Rustlang.Rustup -e
```

- 2 つ目は C++ のビルドツールで、数 GB の空き容量が必要です。Visual Studio の「C++ によるデスクトップ開発」が入っていれば不要です
- Rust の版は `rust-toolchain.toml` で決めています。最初のビルドのときに、その版が自動で導入されます
- Unity と Node.js は、それぞれの組み込み例を確認するマイルストーンから使います

### テスト用の clone
好きな場所で PowerShell を開き、次を実行します。開発用とは別のフォルダにしてください。

```powershell
git clone https://github.com/BraveFive/tcg-engine.git tcg-engine-playtest
```

準備ができたかは、作ったフォルダの中で次を実行して確かめます。対戦ツールの名前と版番号が表示されれば完了です。

```powershell
cargo run --release -p tcg-engine-cli
```

### 誤検出されたとき
ローカルでビルドした実行ファイルが、まれにセキュリティソフトに誤検出されることがあります。
その場合は、テスト用の clone のビルド出力先だけを除外に登録してください。
ビルド出力先は `target` フォルダです。Microsoft Defender の場合は、管理者権限の PowerShell をテスト用の clone のフォルダで開いて実行します。

登録:

```powershell
Add-MpPreference -ExclusionPath (Resolve-Path .\target).Path
```

解除（設定は解除するまで残ります）:

```powershell
Remove-MpPreference -ExclusionPath (Resolve-Path .\target).Path
```

## 動作確認の手順（G3）
1. PR に届いた最新の「【Claude】確認をお願いします」コメントのコマンドを、テスト用の clone のフォルダで開いたターミナルに貼り付けて実行する（ビルドして起動する）
2. 試験項目書を見ながら遊び、結果を PR にコメントする（書き方は [docs/PROCESS.md](docs/PROCESS.md)）

- テスト用の clone は、開発用とは別に作って動作確認専用にし、編集しない。コマンドは手元の変更を破棄して、指定のコミットに切り替える
- コマンドはブランチ名ではなくコミットを指定している。修正のたびに新しいコメントが届くので、常に最新のものを使う

## 開発の進め方
このライブラリは、Claude Code によるゲート駆動の自律開発で作っています。
使う技術とその理由は [docs/decisions/0001-tech-stack.md](docs/decisions/0001-tech-stack.md)、進め方は [docs/PROCESS.md](docs/PROCESS.md)、Claude が従うルールは [CLAUDE.md](CLAUDE.md) にあります。

## ライセンス
[MIT](LICENSE)

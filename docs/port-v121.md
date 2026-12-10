# Port do trabalho para o upstream v1.2.1 (branch `juncao-v121`)

Base: tag `v1.2.1` = `2d63cd79f312485381d2c45364ac6eadfc1e4515` (larpcity/larp,
main Windows NVIDIA; 34 commits depois da v1.2.0). Fonte: o worktree v120
(`scarllet-larp-darne-v120`, branch `juncao-v120`), o mais novo: o staged dele
(com a correção do `lastinput`) e as duas mudanças ainda não staged lá
(`keymap_default.tsv` de 06/12 23:51, com `INPUT_AMBIENT_INFO_INSPECT` = E, e
o `LARP_SHADER_REPLACE` do launcher v120). Relatório do port anterior:
`docs/port-v120.md`.

## Método

1. Cópia do índice do v120, com as duas mudanças do working tree somadas nela
   (`GIT_INDEX_FILE` na cópia): árvore e commit solto `85f9710` com pai
   `v1.2.0` (ref `refs/tmp/juncao-v120-snapshot`). Índice e working tree do
   v120 não foram tocados.
2. `git worktree add -b juncao-v121 ... v1.2.1` e `git cherry-pick -n 85f9710`
   (base `v1.2.0`): **nenhum conflito textual**. Arquivos que os dois lados
   mexeram: `Cargo.lock`, `dlss.rs`, `host.rs`, `pipeline/blobs.rs`,
   `pipeline/make.rs`, `gameinput.rs`, `settings.rs`, `settings/menu.rs`,
   `docs/environment-variables.md`, todos fundidos limpos.
3. Revisão de intenção nos de GPU: um caso (abaixo, #1640).
4. #1858 do main do upstream (`3a4c0c7`, depois da v1.2.1; idêntico a
   `RE\upstream-prs\pr1858.diff`) aplicado com `git apply --3way`: um
   conflito em `host.rs`.
5. #432 (aberta) não entrou.

## Decisões

| Onde | Decisão |
|---|---|
| `pipeline/make.rs` (#1640) | O upstream passou a fazer o que a nossa regra das variantes quad fazia: variante não duradoura nunca segura o draw (a base desenha enquanto os workers fazem a variante), e fica feita depois de feita. Mantida a dele; a nossa (`quad_blocks`/`quad_wait` e o teste) saiu, porque repetia o mesmo teste antes do dele. `LARP_QUAD_WAIT=1` continua valendo como segundo nome de `LARP_QUAD_VARIANT_WAIT=1` (os launchers antigos não quebram). |
| `host.rs` (#1858) | O nosso bloco de criação do dispositivo (placa escolhida pela página Gráficos, `chosen_host_device`, `display::device_made_on`) mantido, e o `samplers::prime(&device)` do #1858 logo depois, antes de qualquer outra coisa criar sampler estático, como a PR pede. |
| Demais | Merge limpo, sem mudança de intenção. #1691 (wave32), #1769 (tradução), #1549, #1617 etc. vieram como o upstream escreveu. |

## Efeito do #1858 no cache

O #1858 põe os lugares dos samplers estáticos no nome de cada blob ("blobs
written before this are not read"). Então, apesar da nota da v1.2.1 (99,7% dos
blobs da v1.2.0 valem), com o #1858 os blobs de pipeline do `cache-v120`
**não são lidos** pelo nome novo: a primeira partida compila os pipelines de
novo.

Cópia feita em 07/12 com o jogo fechado: `cache-v121` = `cache-v120` **sem a
pasta de blobs** (`pipelineslobs-windows-v1-...-plain\`, 2,9 GB que o
#1858 não lê) e sem o diário `inflight-13364.log` (um diário sem `X` copiado
viraria "suspeitos" na partida seguinte). Foram copiados: `images\`,
`shaders\`, `dstorage\` e as listas `created-pipelines.bin`,
`created-shaders.bin`, `drawn-pipelines.txt`, `quad-pipelines.txt` (o hold
faz todos os pipelines das partidas anteriores e mantém os desenhados). Motivo:
o C: tinha 6,3 GB livres; a cópia inteira (5,1 GB) deixaria ~1 GB, com 2,9 GB
inúteis. Ficaram 4,1 GB livres. O `cache-v120` está intacto (5,1 GB).

Dado do teste do líder (v1.2.0 sem #1858): abertura 1, com o pipeline do
`191ecaed` recém-compilado, sem blocos no tronco da árvore; abertura 2, com o
cache quente, blocos em degraus no mesmo lugar e câmera
(`D:\dev\GTA6\REb1-mundo-topo.png`, `ab2-mundo-topo.png`). É o padrão
que o #1858 corrige: blob lido numa partida em que os samplers estáticos
ganharam outra numeração.

## Cargo (target `target-v121`)

- `cargo test --workspace`: passa (larp 40, larp-core 23, larp-formats 43,
  larp-game 68, larp-gpu 209, larp-hle 293, larp-loader 5, larp-shader 51; 0 falhas).
- `cargo check --workspace --features diagnostics`: passa.
- `cargo build --release -p larp`: passa (`target-v121elease\larp.exe`,
  07/12 00:02). `target\shader-replace\` com 174 `.dxil` (o número da
  release v1.2.1), incluindo `nvidia-od91ecaed66eea3b1.compute.dxil`.

## Launcher

`tools\jogar-larp-linha-v121.bat` (CRLF), cópia do v120 com o exe do
`target-v121`, `LARP_CACHE_DIR=%LOCALAPPDATA%\larp\cache-v121` e
`LARP_SHADER_REPLACE=D:\dev\GTA6\scarllet-larp-darne-v121\target\shader-replace`.
Essa pasta é gerada pelo build: `apps\larp\build.rs` compila os
`shaders\replace\` com o dxc (do `DXC`, do Windows Kits ou do PATH) e grava em
`<repo>\target\shader-replace`, qualquer que seja o `CARGO_TARGET_DIR`. Não
foi executado.

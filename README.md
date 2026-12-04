<p align="center">
  <img src="assets/icon.png" alt="Daijiro Desk" width="128" />
</p>

<h1 align="center">Daijiro Desk</h1>

<p align="center">
  Companheiro minimalista de foco em pixel art 32×32 para Linux, protagonizado pelo <strong>Daijiro</strong>.<br/>
  Um card único, compacto e retrátil com fluxo linear e companhia silenciosa.
</p>

## Como funciona

O **Daijiro Desk** opera em um único card flutuante com 4 estados lineares, sem janelas secundárias nem notificações intrusivas:

1. **Idle:** Exibe o Daijiro em pixel art 32×32 (com café pela manhã e tranquilo no resto do dia), o botão **Focar** e o total focado no dia atual (`Hoje: Xm`).
2. **Configurando Foco:** O mesmo card se expande internamente para informar a tarefa atual e escolher o tempo de foco (`10–60 min` ou personalizado) e de pausa (`Sem pausa`, `5–20 min` ou personalizado) em menus expansíveis compactos.
3. **Foco Ativo:** O card recolhe para o mínimo, exibindo apenas o Daijiro e uma barra fina de progresso. Em segundo plano, detecta a janela ativa para espelhar a atividade (**Escrita**, **Leitura/Estudo** ou **Foco Geral**). Clicar no card revela a tarefa e os controles de **Pausar** ou **Encerrar**.
4. **Pausa:** Ao finalizar o foco, soma os minutos ao total diário, toca um efeito 8-bit curto (se o som estiver ativo) e inicia a pausa com as opções **Pular pausa** e **Concluir**.

## Detalhes técnicos

- **Stack:** Rust (edition 2024) + `iced` 0.14 (`canvas` + `tokio`), compilado como binário nativo leve.
- **Assets embarcados:** Sprites 32×32, ícone 64×64 e efeitos sonoros 8-bit sintetizados diretamente no código, sem dependência de arquivos externos em modo `--release`.
- **Detecção de janela ativa (`WindowWatcher`):** Arquitetura desacoplada por trait com suporte a KDE Plasma (`kdotool`), Hyprland (`hyprctl`), Sway (`swaymsg`), COSMIC, X11 (`xdotool`) e fallback seguro para modo manual.
- **Sempre acima (`Topo`):** Combina `window::set_level` com reforço via compositor (`kdotool`, `hyprctl` e `wmctrl` no Ubuntu/X11).
- **Resiliência pós-hibernação:** Temporizadores baseados em timestamps reais (não apenas contagem de ticks), mantendo precisão após suspensão ou hibernação.
- **Persistência enxuta (XDG):** Salva apenas preferências (`prefs.txt`) e minutos focados por data (`daily_totals.csv`) em `~/.local/share/daijiro-desk/`, zerando o contador diário à meia-noite.

## Como instalar e usar

### Compilar e instalar

Requer Rust (`cargo`) instalado no sistema:

```bash
cargo build --release
./install-linux.sh
```

> **Dica para Ubuntu / X11:** instalar `wmctrl` (`sudo apt install wmctrl`) melhora o comportamento do botão **Topo** em sessões X11. No KDE Plasma Wayland, `kdotool` habilita o espelhamento automático de janelas e o modo sempre acima.

### Controles do card

- **`✥`:** Arrastar o card para qualquer posição da tela.
- **`Topo`:** Alterna o modo **sempre acima** das outras janelas.
- **`♪`:** Ativa ou silencia os efeitos sonoros 8-bit.
- **`_`:** Minimiza para segundo plano mantendo o temporizador e o som rodando normalmente.
- **`×`:** Salva os minutos concluídos e encerra o aplicativo por completo.

## Licença

Distribuído sob a licença **GNU General Public License v3.0 (`GPL-3.0-or-later`)**. Veja [`LICENSE`](LICENSE).

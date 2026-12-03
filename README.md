# Central do Léo — v3.0 Universal (Rust + Iced)

Companheiro desktop de foco em **Rust** (`iced` 0.14 puro) estrelado pelo **Léo**, um gatinho frajola em pixel art 32×32 com paleta monocromática suave.

## Compatibilidade Universal (v3.0)
- **Qualquer interface gráfica Linux (e portável para Windows/macOS):** migrado para `iced` puro (sem dependência de `wlr-layer-shell`), com pop-up sem bordas, transparente, sempre acima (`AlwaysOnTop`) e **arrastável livremente (`✥`)** para qualquer lugar da tela!
- **Detector multi-ambiente (`src/detector.rs`):** detecta automaticamente **KDE Plasma** (`kdotool`), **Hyprland** (`hyprctl`), **Sway** (`swaymsg`), **X11** (`xdotool` — XFCE, Cinnamon, MATE, Mint, i3) e cai suavemente para o modo **Pomodoro / Manual** no GNOME Wayland ou em sistemas sem ferramenta instalada.

## Funcionalidades
- **Central do Léo + Pop-up sob demanda:** inicia na Central e ativa o pop-up flutuante pelo botão `Ativar Pop-up`.
- **Pomodoro por Projeto:** crie projetos em **Escrita**, **Leitura** e **Estudo** com pausa real (`Pausar` / `Retomar` / `↺`) e presets (`25/5`, `50/10`, `15/3`).
- **Métricas (Dia, Semana, Mês e Ano):** resumo diário e semanal por padrão (expansível para mês e ano) salvo em `~/.local/share/leo-companion/history.csv`.
- **Sobrevivência, Moedas & Lojinha:** ganhe moedas apenas concluindo blocos de Pomodoro e metas diárias (1h, 2h, 4h) para comprar comida e cuidar da Vida e Fome do Léo.
- **Lembretes de Hábitos:** alertas por horário (`HH:MM`) com notificação no desktop e escala de raiva animada.
- **Mini-Chat Híbrido & Backup:** cérebro local em Rust + suporte opcional a **Ollama Local** e **Gemini API**, além de backup diário automático e exportar/restaurar `.tar.gz`.

## Como compilar e rodar

```bash
cargo build --release
./target/release/desktop-companion
```

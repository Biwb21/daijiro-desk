<p align="center">
  <img src="assets/icon.png" width="128" alt="Daijiro Desk" />
</p>

<h1 align="center">Daijiro Desk</h1>

<p align="center">
  Companheiro desktop de foco em <strong>Rust</strong> (<code>iced</code> 0.14) estrelado pelo <strong>Daijiro</strong>, um gatinho frajola em pixel art 32×32 com paleta monocromática suave.
</p>

## Compatibilidade Universal
- **Qualquer interface gráfica Linux:** construído em `iced` puro, com pop-up sem bordas, transparente, sempre acima (`AlwaysOnTop`) e **arrastável livremente (`✥`)** para qualquer ponto da tela.
- **Detector multi-ambiente (`src/detector.rs`):** detecta automaticamente **KDE Plasma** (`kdotool`), **Hyprland** (`hyprctl`), **Sway** (`swaymsg`), **X11** (`xdotool` — XFCE, Cinnamon, MATE, Mint, i3) e funciona em modo **Pomodoro / Manual** no GNOME Wayland ou sem ferramenta instalada.

## Funcionalidades
- **Daijiro Desk + Pop-up sob demanda:** abre na janela principal e ativa o pop-up flutuante pelo botão `Ativar Pop-up`.
- **Pomodoro por Projeto:** organize projetos em **Escrita**, **Leitura** e **Estudo** com pausa real (`Pausar` / `Retomar` / `↺`) e presets (`25/5`, `50/10`, `15/3`).
- **Métricas (Dia, Semana, Mês e Ano):** resumo diário e semanal por padrão (expansível para mês e ano) salvo em `~/.local/share/daijiro-desk/history.csv`.
- **Sobrevivência, Moedas & Lojinha:** ganhe moedas concluindo blocos de Pomodoro e metas diárias (1h, 2h, 4h) para comprar comida e cuidar da Vida e Fome do Daijiro.
- **Lembretes de Hábitos:** alertas por horário (`HH:MM`) com notificação no desktop e escala de raiva animada.
- **Mini-Chat Híbrido & Backup:** cérebro local em Rust + suporte opcional a **Ollama Local** e **Gemini API**, além de backup diário automático e exportar/restaurar `.tar.gz`.

## Instalação Rápida (Linux)

Baixe o `.deb` (Ubuntu/Debian/Mint) ou o `.tar.gz` (Arch/CachyOS/Fedora/outras distros) na aba **Releases**. No `.tar.gz`, basta extrair e rodar:

```bash
./install-linux.sh
```

## Compilar do código-fonte

```bash
cargo build --release
./install-linux.sh
```

## Licença

Distribuído sob a licença **GNU General Public License v3.0 (GPL-3.0-or-later)**. Veja o arquivo [`LICENSE`](LICENSE) para mais detalhes.

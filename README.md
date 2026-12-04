<p align="center">
  <img src="assets/icon.png" alt="Daijiro Desk" width="128" />
</p>

<h1 align="center">Daijiro Desk</h1>

<p align="center">
  Companheiro de escrivaninha em pixel art para Linux, protagonizado pelo <strong>Daijiro</strong> (gato frajola 32×32 em cena 64×36).<br/>
  Ritual matinal minimalista, companhia silenciosa no fluxo e gamificação gentil sem punição.
</p>

## Principais Recursos

- **Ritual de Despertar (Modo Manhã):** Check-in rápido de 3 hábitos configuráveis, **Regra das 3 Âncoras** (reset limpo à meia-noite, sem pendências atrasadas) e **Pomodoro de Ignição (15 min)** para vencer a inércia inicial.
- **Companhia Silenciosa & Espelhamento:** Detecta a janela ativa (KDE Plasma, Hyprland, Sway, COSMIC, X11 ou modo manual) e espelha Escrita, Leitura e Estudo/Física com zero pop-ups ou balões durante o foco.
- **Gamificação Gentil (Sem Punição):** Barra de **Disposição** no lugar de vida/fome (ao esvaziar, Daijiro tira um cochilo em *modo bolinha de pelo*), petiscos e **objetos permanentes** na cena 64×36 (pilha de livros, vasinho de planta, almofada e luminária de mesa).
- **Encerramento Noturno:** Ativado automaticamente às 20h (configurável) ou manualmente, com resumo leve do tempo focado.
- **Hub Central & Destrave (IA) opcional:** Métricas limpas (Hoje/Semana + Mês/Ano), Cantinho, backups automáticos `.tar.gz` e módulo discreto de destrave socrático (Local, Ollama ou Gemini API).

## Compilar e Instalar (Linux)

```bash
cargo build --release
./install-linux.sh
```

## Licença

Distribuído sob a licença **GNU General Public License v3.0 (GPL-3.0-or-later)**. Veja o arquivo [`LICENSE`](LICENSE).

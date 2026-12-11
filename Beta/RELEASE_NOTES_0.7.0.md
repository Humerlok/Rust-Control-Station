# Rust Control Station beta 0.7.0

## Simulação (SITL) — novo
- Nova página **Flight > Simulation** que roda o ArduPilot SITL (Copter) direto do programa. O botão Start conecta no simulador e abre o Flight Data, como se fosse um drone real.
- Firmware: baixa o build oficial (Windows: Stable/Beta/Dev do Mission Planner; Linux: qualquer versão do manifesto) ou usa um executável seu ("Own executable…").
- Veículo: quad, hexa, Y6, octa e octa-quad coaxial. Você pode escolher um modelo `.json` e um arquivo `.param` do seu computador (nada vem embutido; só o caminho fica salvo).
- O ponto de decolagem é escolhido no mapa.
- Vento, GPS, sensores, vibração, bateria e velocidade da simulação têm campos próprios, sem abrir a lista de parâmetros, e valem ao vivo com o simulador rodando.
- Falhas ao vivo: motor (com % de empuxo restante), perda e interferência de GPS, perda de rádio, bússola, barômetro, IMU, vibração e empurrões (shove/twist).
- Fechar o programa ou clicar em Stop encerra o simulador.

## Correções do SITL
- Linux: o simulador não carregava o modelo `.json` quando o caminho era absoluto; agora o programa copia o modelo para a pasta de trabalho do simulador a cada Start.
- Na primeira partida o firmware demorava a responder e os controles de vento, vibração e twist apareciam desativados; a detecção dos parâmetros agora espera o boot.
- Linux ARM: a barra de Start não fica mais espremida em janelas baixas, e o programa avisa que os builds oficiais para ARM são de 32 bits (podem não rodar em computadores ARM 64 bits sem suporte a 32 bits; use "Own executable…").

Inclui tudo da 0.6.2.

## Limitações conhecidas
- Só Copter por enquanto (sem Plane/Rover). O SITL só foi testado com o build Stable 4.7.3, no Windows, no Linux x86_64 (WSL2) e no Linux ARM (Jetson Orin); a janela do app no Linux x86_64 não foi aberta.
- Mesmas da 0.6.2; ainda não validado com veículo real.

# Rust Control Station beta 0.8.0

## Joystick — novo
- Em **Flight Data > Actions** há um botão **Joystick** que abre a janela de configuração, como no Mission Planner: 18 canais RC (eixo, inverter, expo), elevons, MANUAL_CONTROL, 15 funções de botão e salvar/importar/exportar o perfil.
- **Detect** em cada eixo e botão (mexa o eixo de ponta a ponta ou aperte o botão) e um painel **Live input** mostram a entrada ao vivo.
- Windows: lê o joystick por DirectInput, inclusive com a janela em segundo plano. Linux: evdev.
- Segurança: não envia sem veículo, nem em Replay; ao parar, desconectar, trocar de veículo ou perder o dispositivo, o controle é liberado. Canais sem mapeamento são enviados como "ignorar". Como no Mission Planner, Arm, Disarm e Takeoff agem com um único toque no botão.

## Simulação
- A bateria do SITL passa a descarregar quando uma capacidade é definida, e a tela avisa isso.

Inclui tudo da 0.7.0.

## Limitações conhecidas
- Testado só com um gamepad Logitech F310 (visualmente na janela); ainda não validado enviando a um veículo real ou ao SITL, nem com hat/POV, manches de voo e rádios em modo USB.
- O leitor de joystick do Linux (evdev) não foi compilado nem testado aqui.
- Mesmas da 0.7.0.

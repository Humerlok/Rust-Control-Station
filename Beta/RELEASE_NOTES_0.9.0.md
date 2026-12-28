# Rust Control Station beta 0.9.0

## Visual novo
- Conjunto próprio de ícones no menu, na barra superior, nas ações, nos mapas, nas mensagens e na maioria dos botões. Os textos continuam em todos eles.
- Novos marcadores de veículo e de home no mapa, e ilustrações nas telas vazias (sem conexão, sem log).
- Confirmações perigosas mostram um triângulo de alerta no botão que confirma.
- O item ativo do menu lateral ocupa a largura toda.

## HUD
- Ao puxar o canto inferior, o HUD acompanha o mouse: o topo fica parado e ele cresce para baixo, para o lado ou na diagonal, até a borda do mapa.
- O HUD agora começa no canto superior esquerdo do mapa. Na primeira abertura ele aparece lá, mantendo a largura salva; arraste pela barra de cima para mudar de lugar, duplo clique nela para voltar ao padrão.

## Correções
- Joystick: a mensagem ao perder o link é sempre "link lost".

Inclui tudo da 0.8.0.

## Limitações conhecidas
- O visual novo e o HUD foram conferidos no navegador com dados simulados; ainda não com um veículo real, nem no Windows.
- Em Linux antigos, com WebKitGTK anterior ao 2.36, os ícones dos botões podem ficar desalinhados.
- Mesmas da 0.8.0.

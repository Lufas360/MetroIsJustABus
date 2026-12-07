# Guia para compreender e apresentar o frontend de passageiros

Este guia descreve a versão atual de 009. Os resultados locais não representam
aprovação independente, integração com o backend futuro nem execução num ambiente
remoto. O histórico real de tarefas e correções está em docs/evidence/ai-log.csv.

## O que consegues demonstrar

No início, escolhe a paragem para consultar as três próximas partidas programadas.
A escolha fica guardada neste navegador. Cada partida indica a linha e o destino
e abre o horário completo na data de serviço correspondente. A consulta inclui
viagens que passam depois da meia-noite e exclui as que terminam nessa paragem.
O quadro usa os horários públicos da rede e identifica os horários de demonstração.

A navegação de passageiros reúne Início, Mapa, Horários, Bilhetes e Conta.
As contas de operador e administrador têm uma ligação à área de operação após a
verificação da sessão. O validador mantém a entrada direta em `/validator`.

No computador, o mapa fica à esquerda e a consulta no painel direito. Escolhes
linha, percurso/sentido e paragem. O quadro de partidas mostra a hora na coluna
da esquerda e os minutos à direita, como num horário afixado numa paragem.
Os segundos aparecem quando não são zero. Podes mudar a data das saídas.

As cores das linhas vêm da API. Os autocarros têm um SVG amarelo quando a posição
é recente e cinzento quando só conhecemos a última posição. A lista de autocarros
fica em “Autocarros em circulação”, separada da consulta dos horários.

Também tens “Linhas e paragens” e “Pesquisar viagem”. A pesquisa mostra viagens
diretas entre duas paragens na data escolhida; não calcula transbordos.

## De onde vêm os dados

~~~mermaid
flowchart LR
  A[Browser: React] -->|HTTP /api| B[nginx ou proxy Vite]
  B --> C[core-api dos colegas]
  C -->|JSON| A
  A --> D[GeoJSON e MapLibre]
  A --> E[Quadro de partidas e pesquisa]
~~~

O frontend não lê a base de dados. Os traçados e horários vêm do contrato HTTP
de 001; o mapa de fundo usa mosaicos OpenStreetMap. Não temos uma segunda lista
fixa de linhas ou paragens no código.

| Pedido em /api/v1 | Para que serve |
| --- | --- |
| /lines e /lines/{id} | Linhas, cores, percursos e coordenadas |
| /stops | Nomes sugeridos na pesquisa |
| /trips?stop=...&date=... | Passagens de uma paragem |
| /trips?line=...&date=... | Viagens completas para comparar origem e destino |
| /network/sources | Data e atribuições dos dados |
| /vehicles | Lista de autocarros por consulta periódica |
| /live | Atualizações SSE quando o backend as disponibilizar |

## Decisões que deves saber explicar

**Percurso e sentido:** uma linha pode ter percursos diferentes. Mostramos as
paragens de uma variante por ordem; não juntamos os dois sentidos. Ao mudar de
linha ou percurso limpamos a paragem e os horários antigos.

**Coordenadas:** GeoJSON usa longitude antes de latitude. Mantemos plataformas
com coordenadas diferentes mesmo quando têm o mesmo identificador de paragem.
Um traçado em falta não é substituído por uma reta inventada.

**Data de serviço:** uma viagem do dia 10 pode passar às 00:20 do dia 11. A consulta
continua a ser do dia 10; o quadro identifica a passagem no dia 11. Apresentamos
as horas em Europe/Lisbon, independentemente do fuso horário do computador.

**Partida e chegada:** expected_at/expected_local continuam a representar a partida.
O Simão propôs arrival_at/arrival_local na issue #64. O frontend já aceita estes
campos opcionais: se houver chegada, usa-a no destino; se faltar, usa expected_at
com a indicação “Hora prevista no destino”. Os detalhes da paragem indicam quando
a chegada não está disponível, sem a apresentar como confirmada.

**Pesquisa:** primeiro encontramos linhas comuns às duas paragens; depois pedimos
as viagens completas dessas linhas. Só juntamos origem e destino dentro da mesma
viagem, com a origem antes do destino. A duração usa a partida da origem e a
chegada do destino quando existe, ou a hora prevista como referência quando falta.
Mostramos todas as opções da data, não apenas as próximas saídas.

**Erros:** uma falha de rede não significa que não há serviço. Distinguimos erro,
horário inexistente e ausência de viagens. Há repetição, cancelamento e proteção
contra respostas antigas que cheguem depois de mudares a seleção.

**Atualização dos autocarros:** tentamos ligar ao stream. O snapshot substitui
a lista completa; cada evento vehicle atualiza um autocarro, mesmo que só mude o
atraso. Até chegar um snapshot, e após falha da ligação, continuamos a consultar
/vehicles. O painel indica qual o modo em uso.

O atraso vem do backend: positivo significa atraso, negativo adiantamento, zero
“a horas” e null/desconhecido não é zero. O servidor aplica a regra dos 30 segundos
e envia stale=true para indicar “posição desconhecida”; o autocarro fica cinzento.
Não comparamos a data da posição com o relógio do computador, que pode estar errado.
Se a ligação falhar, mantemos o último estado recebido e mostramos o erro de atualização;
a atualização seguinte pode recuperar o estado. A frescura depende dos dados do servidor.
O backend real de #65/#66 e a ativação das rotas pertencem aos colegas; os testes
com um stream de exemplo não provam que esse backend já está ativo.

## Onde procurar no código

| Ficheiro em web/src | Responsabilidade |
| --- | --- |
| api/client.ts e types.ts | Pedidos e campos consumidos |
| api/useRequest.ts | Carregamento, erro, repetição e cancelamento |
| api/useVehicles.ts | Stream, alternativa periódica e posição antiga |
| api/stopTimes.ts | Escolha da chegada ou referência prevista no destino |
| pages/networkGeometry.ts | Dados da API para GeoJSON |
| components/NetworkMap.tsx | Mapa, worker, camadas, SVG e popup seguro |
| pages/MapPage.tsx e components/MapStopBrowser.tsx | Painel de linha, percurso e paragem |
| components/StopSchedule.tsx e DepartureBoard.tsx | Consulta e grelha de partidas |
| pages/NetworkPage.tsx e scheduleLinks.ts | Navegação com seleção no URL |
| pages/JourneyPage.tsx e directJourneys.ts | Pesquisa dentro da mesma viagem |
| components/NetworkSources.tsx | Atribuições carregadas separadamente |

O MapLibre tem um worker incluído no build. Esperamos que o mapa esteja pronto
antes de desenhar os dados, porque a API pode responder primeiro. No popup usamos
texto e ligações criadas com DOM; não interpretamos nomes da API como HTML.

## Demonstração para a defesa

1. Abre o site, escolhe S1 e um percurso como Coimbra B → Serpins.
2. Escolhe uma paragem e a data 2026-11-10. Explica como ler hora e minutos.
3. Abre os detalhes das passagens e distingue partida, chegada desconhecida e
   data de serviço. Muda de data e de sentido.
4. Clica numa paragem no mapa e abre a ligação de horários. Recarrega a página:
   a seleção passa no URL e é validada contra os dados da API.
5. Em “Pesquisar viagem”, escolhe Coimbra B e Serpins. No separador Network do
   browser, encontra as duas paragens dentro da mesma viagem da resposta /trips.
6. Explica o estado dos autocarros e a diferença entre stream e consulta periódica.
7. Repete as escolhas com teclado e num ecrã estreito.

~~~powershell
npm --prefix web run lint
npm --prefix web run typecheck
npm --prefix web test
npm --prefix web run build
~~~

Os testes com respostas controladas verificam erros e mensagens fora de ordem.
O Chrome e a API reais complementam esses testes. Não medimos desempenho ou
produção a partir de configurações ou de uma simples resposta de saúde.

## Responsabilidade

O teu trabalho é o frontend de passageiros. Backend, dados, importadores,
migrações, contratos partilhados e infraestrutura pertencem aos colegas.
Quando é preciso mudar essas áreas, pedimos aos responsáveis no GitHub.
A tentativa anterior de alterar o backend foi retirada; a evidência histórica
regista a correção, não uma implementação de backend aceite.

Registo/login, compras, QR e inbox são os próximos incrementos, depois dos
contratos necessários e das respetivas revisões. Os placeholders não são
funcionalidades concluídas.

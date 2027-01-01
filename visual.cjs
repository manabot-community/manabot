const {chromium} = require(process.cwd()+'/node_modules/playwright');
const {sample,catalog} = require('./pool.json');
const {createServer} = require(process.cwd()+'/node_modules/vite');
(async () => {
const server = await createServer({server:{port:5387,strictPort:true}});
await server.listen();
const browser = await chromium.launch();
try {
 const page=await browser.newPage({viewport:{width:1280,height:800}});
 page.setDefaultTimeout(8500);
 page.on('pageerror', e=> console.log('error',e));
 page.on('console',m=>{if(m.type()==='error')console.log(m.text().slice(0,400))});
 await page.route('**/api/**', route=>{
 const path=new URL(route.request().url()).pathname;
 return route.fulfill({json:({
 '/api/mode':{mode:'hosted'}, '/api/opponents':{opponents:[]},'/api/deck-pools':catalog,
 '/api/deck-pools/held-out/sample':sample
 })[path]||{}});
 });
 await page.routeWebSocket('**/ws/play',ws=>ws.onMessage(data=>require('fs').writeFileSync(__dirname+'/game.json',data.toString())));
 await page.goto('http://localhost:5387/?colors=ub');
 await page.getByRole('tab',{name:'Pool builder'}).click();
 await page.getByText('Deal another pool').waitFor();
 await page.evaluate(()=>document.fonts.ready);
 for(const theme of ['light','dark']){
 await page.emulateMedia({colorScheme:theme});
 await page.waitForTimeout(350);
 if(theme==='dark') await page.evaluate(()=>window.scrollTo(0,document.body.scrollHeight));
 await page.screenshot({path:__dirname+'/'+theme+'.png'});
 }
 await page.getByRole('button',{name:'Remove Island'}).click();
 await page.getByRole('button',{name:'Add Swamp'}).click();
 await page.getByRole('button',{name:'Start game'}).click({timeout:2000});
 await page.setViewportSize({width:390,height:844});
 console.log(await page.evaluate(()=>[document.body.scrollWidth,innerWidth]));
}finally{await browser.close();await server.close()}
})().catch(e=>{console.error(e);process.exitCode=1})

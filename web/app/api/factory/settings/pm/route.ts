export async function GET(){return Response.json({available:false})}
export async function PATCH(req:Request){const b=await req.json().catch(()=>null);if(!b||typeof b.nudgeEnabled!=='boolean'||Object.keys(b).length!==1)return Response.json({title:'invalid'},{status:422});return Response.json({savedNudgeEnabled:b.nudgeEnabled,restartRequired:true})}
